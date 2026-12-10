// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 接続の土台（段1設計 1）：iroh の `Endpoint`（秘密鍵は端末の鍵）、`Router`（本手順と iroh-blobs）、blob の置き場、受け取った物の列。

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use core_common::error::Event;
use core_common::ids::DeviceId;
use core_identity::grants::ImportResult;
use iroh::endpoint::presets;
use iroh::endpoint::{Connection, RelayMode};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey, TransportAddr};
use iroh_blobs::api::Store;
use iroh_blobs::store::fs::FsStore;
use iroh_blobs::store::mem::MemStore;
use iroh_blobs::BlobsProtocol;
use zeroize::Zeroizing;

use crate::peers::{Device, Peer};
use crate::{syn, SyncEnv, ALPN};

/// 待っている側の状態（QR を出した新しい端末、相手の QR を出した側）。
#[derive(Clone)]
pub struct LinkWait {
    pub nonce: [u8; 16],
    /// 合い言葉（SPAKE2 の秘密）。QR の時は無し。
    pub phrase: Option<Vec<u8>>,
}

#[derive(Clone)]
pub struct ContactWait {
    pub phrase: Option<Vec<u8>>,
}

/// 受け取った物（app-client が `take_inbound` で引き取る）。
#[derive(Debug)]
pub enum Inbound {
    /// この端末がリンクされた（鍵を受けた）。
    Linked(Device),
    ContactPending(Peer),
    /// 確認済みの相手が鍵を作り直し、宣言でたどれたので新しいルートに替えた（安全番号が変わる。段2設計 1）。
    ContactRotated(Peer),
    /// 書類（第2章 5.4 の確かめの結果）。
    Document(Box<ImportResult>),
    /// 届いたテンプレート（`inbox/templates/` の置き場）。
    Template(PathBuf),
    Removed(DeviceId),
    /// 相手の参照情報の版が新しい（包みは `PeerBundleSource` に置いた）。
    BundleOffered(u32),
    /// 端末と同期した（受けた行の数）。
    Synced(DeviceId, u32),
}

pub struct Shared {
    pub env: Arc<SyncEnv>,
    pub store: Store,
    pub endpoint: OnceLock<Endpoint>,
    pub inbound: Mutex<Vec<Inbound>>,
    pub link_wait: Mutex<Option<LinkWait>>,
    pub contact_wait: Mutex<Option<ContactWait>>,
    pub seed: Zeroizing<[u8; 32]>,
    /// 相手から受けた参照情報の包み（core-ref の `BundleSource` として差し出す）。
    pub bundle: Mutex<Option<(u32, Vec<u8>)>>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Shared")
    }
}

impl Shared {
    pub fn endpoint(&self) -> &Endpoint {
        self.endpoint.get().expect("endpoint set at start")
    }
    pub fn push(&self, i: Inbound) {
        self.inbound.lock().unwrap().push(i);
    }
    pub fn device_pubkey(&self) -> [u8; 32] {
        ed25519_dalek::SigningKey::from_bytes(&self.seed)
            .verifying_key()
            .to_bytes()
    }
    pub fn sign_with_device_key(&self, msg: &[u8]) -> Vec<u8> {
        use ed25519_dalek::Signer as _;
        ed25519_dalek::SigningKey::from_bytes(&self.seed)
            .sign(msg)
            .to_bytes()
            .to_vec()
    }
}

/// 参照情報の包み（第8章 3.4）を core-ref に渡す口（第11章 7.1 の依存の逆転）。
pub struct PeerBundleSource(pub Arc<Shared>);

impl core_ref::fetch::BundleSource for PeerBundleSource {
    fn latest(&self) -> Option<(u32, Vec<u8>)> {
        self.0.bundle.lock().unwrap().clone()
    }
}

#[derive(Debug, Clone)]
struct SyncHandler(Arc<Shared>);

impl ProtocolHandler for SyncHandler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        crate::server::serve(self.0.clone(), conn).await;
        Ok(())
    }
}

#[allow(dead_code)]
enum StoreKeep {
    Mem(MemStore),
    Fs(FsStore),
}

pub struct Node {
    rt: tokio::runtime::Runtime,
    router: Router,
    _keep: StoreKeep,
    pub shared: Arc<Shared>,
}

impl Node {
    /// 起動（アプリで1つ）。`in_memory_blobs` は試験用。
    pub fn start(env: Arc<SyncEnv>, in_memory_blobs: bool) -> Result<Arc<Node>, Event> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(2)
            .build()
            .map_err(|_| syn(1))?;
        let seed = Zeroizing::new(env.keystore.device_key()?.to_bytes());
        let mode = if !env.use_relay() {
            RelayMode::Disabled
        } else if env.relays.is_empty() {
            RelayMode::Default
        } else {
            let urls: Vec<iroh::RelayUrl> =
                env.relays.iter().filter_map(|u| u.parse().ok()).collect();
            if urls.is_empty() {
                RelayMode::Default
            } else {
                RelayMode::Custom(iroh::RelayMap::from_iter(urls))
            }
        };
        let blob_dir = env.paths.cache_dir().join("blobs");
        let (keep, store): (StoreKeep, Store) = rt.block_on(async {
            if in_memory_blobs {
                let m = MemStore::new();
                let s: Store = (*m).clone();
                Ok::<_, Event>((StoreKeep::Mem(m), s))
            } else {
                let f = FsStore::load(&blob_dir).await.map_err(|_| syn(7))?;
                let s: Store = (*f).clone();
                Ok((StoreKeep::Fs(f), s))
            }
        })?;
        let shared = Arc::new(Shared {
            env: env.clone(),
            store: store.clone(),
            endpoint: OnceLock::new(),
            inbound: Mutex::new(Vec::new()),
            link_wait: Mutex::new(None),
            contact_wait: Mutex::new(None),
            seed: seed.clone(),
            bundle: Mutex::new(None),
        });
        let (endpoint, router) = rt.block_on(async {
            let endpoint = Endpoint::builder(presets::Minimal)
                .secret_key(SecretKey::from_bytes(&seed))
                .relay_mode(mode)
                .bind()
                .await
                .map_err(|_| syn(1))?;
            let router = Router::builder(endpoint.clone())
                .accept(ALPN, SyncHandler(shared.clone()))
                .accept(iroh_blobs::ALPN, BlobsProtocol::new(&store, None))
                .spawn();
            Ok::<_, Event>((endpoint, router))
        })?;
        let _ = shared.endpoint.set(endpoint);
        Ok(Arc::new(Node {
            rt,
            router,
            _keep: keep,
            shared,
        }))
    }

    pub fn endpoint(&self) -> &Endpoint {
        self.shared.endpoint()
    }
    pub fn id(&self) -> EndpointId {
        self.endpoint().id()
    }
    pub fn block_on<F: std::future::Future>(&self, f: F) -> F::Output {
        self.rt.block_on(f)
    }

    /// 自分の番地（中継と直接の番地。無ければ束ねたソケットの番地）。
    pub fn local_addr(&self) -> EndpointAddr {
        local_addr_of(self.endpoint())
    }

    /// 自分の番地を住所の探し方に公開する。
    pub fn publish(&self) {
        let a = self.local_addr();
        self.shared.env.lookup.publish(&self.shared.seed, &a);
    }

    /// 相手につなぐ（住所を引き、`Limits::for_target(Direct)` の時間で切る）。
    pub async fn connect_async(&self, id: &EndpointId, alpn: &[u8]) -> Result<Connection, Event> {
        let addr = self
            .shared
            .env
            .lookup
            .resolve(id)
            .unwrap_or_else(|| EndpointAddr::new(*id));
        connect_with(self.endpoint(), &addr, alpn).await
    }
    pub fn connect(&self, id: &EndpointId, alpn: &[u8]) -> Result<Connection, Event> {
        self.rt.block_on(self.connect_async(id, alpn))
    }

    pub fn take_inbound(&self) -> Vec<Inbound> {
        std::mem::take(&mut *self.shared.inbound.lock().unwrap())
    }

    pub fn shutdown(&self) {
        let _ = self.rt.block_on(self.router.shutdown());
    }
}

pub async fn connect_with(
    endpoint: &Endpoint,
    addr: &EndpointAddr,
    alpn: &[u8],
) -> Result<Connection, Event> {
    let limits = core_net::limits::Limits::for_target(core_net::limits::Target::Direct);
    match tokio::time::timeout(limits.connect, endpoint.connect(addr.clone(), alpn)).await {
        Ok(Ok(c)) => Ok(c),
        _ => Err(syn(1)),
    }
}

/// `EndpointAddr` を CBOR に（Hello の `addr`）。
pub fn encode_addr(a: &EndpointAddr) -> Vec<u8> {
    let mut v = Vec::new();
    let _ = ciborium::into_writer(a, &mut v);
    v
}
pub fn decode_addr(b: &[u8]) -> Option<EndpointAddr> {
    ciborium::from_reader(b).ok()
}

/// 中継と直接の番地。iroh がまだ番地を知らなければ、束ねたソケットの番地（0.0.0.0 は 127.0.0.1 に）。
pub fn local_addr_of(endpoint: &Endpoint) -> EndpointAddr {
    let a = endpoint.addr();
    if !a.is_empty() {
        return a;
    }
    let addrs: Vec<TransportAddr> = endpoint
        .bound_sockets()
        .into_iter()
        .map(|s| {
            let ip = if s.ip().is_unspecified() {
                std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
            } else {
                s.ip()
            };
            TransportAddr::Ip(std::net::SocketAddr::new(ip, s.port()))
        })
        .collect();
    EndpointAddr::from_parts(endpoint.id(), addrs)
}
