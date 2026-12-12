// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! RFC 4998 Evidence Record Syntax（第3章 4。段1設計 4）。葉は連鎖の先端のハッシュ。

use core_common::error::Event;
use der::asn1::{Any, OctetString, SetOfVec};
use der::{Decode, Encode, Sequence};
use sha2::{Digest, Sha256};
use spki::AlgorithmIdentifierOwned;

use crate::rfc3161::{Attribute, ContentInfo, Imprint, Rfc3161, TsInfo, OID_SHA256};
use crate::tsa;

#[derive(Clone, Debug, PartialEq, Eq, Sequence)]
pub struct ArchiveTimeStamp {
    #[asn1(context_specific = "0", tag_mode = "IMPLICIT", optional = "true")]
    pub digest_algorithm: Option<AlgorithmIdentifierOwned>,
    #[asn1(context_specific = "1", tag_mode = "IMPLICIT", optional = "true")]
    pub attributes: Option<SetOfVec<Attribute>>,
    /// SEQUENCE OF PartialHashtree（PartialHashtree ::= SEQUENCE OF OCTET STRING）。
    #[asn1(context_specific = "2", tag_mode = "IMPLICIT", optional = "true")]
    pub reduced_hashtree: Option<Vec<PartialHashtree>>,
    pub time_stamp: ContentInfo,
}

#[derive(Clone, Debug, PartialEq, Eq, Sequence)]
pub struct EncryptionInfo {
    pub encryption_info_type: der::asn1::ObjectIdentifier,
    pub encryption_info_value: Any,
}

/// `PartialHashtree ::= SEQUENCE OF OCTET STRING`（RFC 4998 の ASN.1。構造体にすると SEQUENCE が1段多くなるので、
/// 並びそのものにする。段1設計 決め61 の ER9）。
pub type PartialHashtree = Vec<OctetString>;

#[derive(Clone, Debug, PartialEq, Eq, Sequence)]
pub struct EvidenceRecord {
    pub version: u8,
    pub digest_algorithms: Vec<AlgorithmIdentifierOwned>,
    #[asn1(context_specific = "0", tag_mode = "IMPLICIT", optional = "true")]
    pub crypto_infos: Option<Vec<Attribute>>,
    #[asn1(context_specific = "1", tag_mode = "IMPLICIT", optional = "true")]
    pub encryption_info: Option<EncryptionInfo>,
    /// ArchiveTimeStampChain ::= SEQUENCE OF ArchiveTimeStamp。
    pub archive_time_stamp_sequence: Vec<Vec<ArchiveTimeStamp>>,
}

/// ハッシュの木（RFC 4998 4.2）：葉を2つずつ組み、組の中は昇順に並べて連結して SHA-256。
pub struct HashTree {
    /// 段ごとの節（段0が葉）。
    pub levels: Vec<Vec<Vec<u8>>>,
}

fn node_hash(mut group: Vec<Vec<u8>>) -> Vec<u8> {
    group.sort();
    let mut h = Sha256::new();
    for g in &group {
        h.update(g);
    }
    h.finalize().to_vec()
}

impl HashTree {
    pub fn build(leaves: &[Vec<u8>]) -> HashTree {
        let mut levels = vec![leaves.to_vec()];
        while levels.last().map(|l| l.len()).unwrap_or(0) > 1 {
            let last = levels.last().unwrap();
            let next: Vec<Vec<u8>> = last.chunks(2).map(|c| node_hash(c.to_vec())).collect();
            levels.push(next);
        }
        HashTree { levels }
    }

    pub fn root(&self) -> Vec<u8> {
        self.levels
            .last()
            .and_then(|l| l.first().cloned())
            .unwrap_or_default()
    }

    /// 葉の添字から、根までの部分木（各段の組の全部のハッシュ）。葉が1つなら空（RFC 4998 4.1：reducedHashtree を置かず、
    /// 時刻証明の刻印が葉そのもの。段1設計 決め61 の ER8）。
    pub fn reduced_for(&self, leaf: usize) -> Vec<PartialHashtree> {
        let mut out = Vec::new();
        let mut idx = leaf;
        for level in &self.levels[..self.levels.len().saturating_sub(1)] {
            let start = idx - idx % 2;
            let group: Vec<OctetString> = level[start..(start + 2).min(level.len())]
                .iter()
                .map(|h| OctetString::new(h.clone()).expect("octet"))
                .collect();
            out.push(group);
            idx /= 2;
        }
        out
    }
}

/// 部分木から根を求める（RFC 4998 4.3 の2・3：最初の組にその葉のハッシュがあり、組ごとに2進の昇順に連結して
/// ハッシュする。組が1つで値が1つでもハッシュする）。部分木が空なら葉が根。
pub fn root_from_reduced(leaf: &[u8], reduced: &[PartialHashtree]) -> Option<Vec<u8>> {
    let mut current = leaf.to_vec();
    for p in reduced {
        let group: Vec<Vec<u8>> = p.iter().map(|h| h.as_bytes().to_vec()).collect();
        if !group.contains(&current) {
            return None;
        }
        current = node_hash(group);
    }
    Some(current)
}

pub struct Ers;

impl Ers {
    fn sha256_alg() -> AlgorithmIdentifierOwned {
        AlgorithmIdentifierOwned {
            oid: OID_SHA256,
            parameters: None,
        }
    }

    /// 木の根（時刻証明の対象）。
    pub fn root_of(leaves: &[Vec<u8>]) -> Vec<u8> {
        HashTree::build(leaves).root()
    }

    /// 最初の ArchiveTimeStamp。`token_der` は根への時刻証明の `TimeStampToken`。
    pub fn archive_timestamp(
        leaves: &[Vec<u8>],
        leaf: usize,
        token_der: &[u8],
    ) -> Result<ArchiveTimeStamp, Event> {
        let tree = HashTree::build(leaves);
        let reduced = tree.reduced_for(leaf);
        Ok(ArchiveTimeStamp {
            digest_algorithm: Some(Self::sha256_alg()),
            attributes: None,
            // 葉が1つなら置かない（RFC 4998 4.1。段1設計 決め61 の ER8）
            reduced_hashtree: (!reduced.is_empty()).then_some(reduced),
            time_stamp: ContentInfo::from_der(token_der).map_err(|_| tsa(3))?,
        })
    }

    /// 更新（4.3）：直前の ATS の時刻証明の DER のハッシュへの新しい時刻証明。
    pub fn renewal(prev: &ArchiveTimeStamp, token_der: &[u8]) -> Result<ArchiveTimeStamp, Event> {
        let _ = prev;
        Ok(ArchiveTimeStamp {
            digest_algorithm: Some(Self::sha256_alg()),
            attributes: None,
            reduced_hashtree: None,
            time_stamp: ContentInfo::from_der(token_der).map_err(|_| tsa(3))?,
        })
    }

    /// 更新の対象のハッシュ。
    pub fn renewal_message(prev: &ArchiveTimeStamp) -> Result<Vec<u8>, Event> {
        prev.time_stamp.to_der().map_err(|_| tsa(3))
    }

    pub fn record(chains: Vec<Vec<ArchiveTimeStamp>>) -> EvidenceRecord {
        EvidenceRecord {
            version: 1,
            digest_algorithms: vec![Self::sha256_alg()],
            crypto_infos: None,
            encryption_info: None,
            archive_time_stamp_sequence: chains,
        }
    }

    /// 連なりの確かめ：最初の ATS は葉から根を再計算して時刻証明の対象と比べ、以後は直前の時刻証明の DER を対象として確かめる。
    pub fn verify_chain(
        chain: &[ArchiveTimeStamp],
        leaf: &[u8],
        roots_pem: &[String],
    ) -> Result<Vec<TsInfo>, Event> {
        let mut infos = Vec::new();
        let mut prev: Option<&ArchiveTimeStamp> = None;
        for ats in chain {
            // 最初の ATS の刻印は根の値そのもの（RFC 4998 4.3 の4）、更新の ATS は直前の時刻証明の DER の SHA-256
            // （5.2。段1設計 決め61）
            let info = match prev {
                None => {
                    // reducedHashtree が無ければ葉が根（RFC 4998 4.1）
                    let reduced = ats.reduced_hashtree.as_deref().unwrap_or(&[]);
                    let root = root_from_reduced(leaf, reduced).ok_or_else(|| tsa(3))?;
                    Rfc3161::verify_token_imprint(
                        &ats.time_stamp,
                        Imprint::Digest(&root),
                        None,
                        roots_pem,
                    )
                }
                Some(p) => {
                    let message = Self::renewal_message(p)?;
                    Rfc3161::verify_token(&ats.time_stamp, &message, None, roots_pem)
                }
            }
            .map_err(|_| tsa(3))?;
            infos.push(info);
            prev = Some(ats);
        }
        Ok(infos)
    }
}
