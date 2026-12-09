// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-045：DNS（第1章 4.2、第6章 5）。hickory-proto で要求を組み、OS の DNS サーバーへ送る。応答の生データを返す（証拠）。

use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use core_common::error::{Category, Event};
use hickory_proto::op::{Message, Query, ResponseCode};
use hickory_proto::rr::{Name, RData, RecordType};

use crate::limits::{Limits, Target};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DnsAnswer {
    pub a: Vec<IpAddr>,
    pub aaaa: Vec<IpAddr>,
    pub ptr: Vec<String>,
    /// 応答の生データ（問い合わせの順に、A・AAAA または PTR）。
    pub raw: Vec<Vec<u8>>,
}

fn net(n: u16) -> Event {
    Event::new(Category::NET, n)
}

pub struct Dns {
    servers: Vec<SocketAddr>,
    per_server: Duration,
    total: Duration,
}

impl Dns {
    /// OS に設定された DNS サーバー（hickory-resolver の system_conf）。
    pub fn system() -> Result<Dns, Event> {
        let (conf, _) = hickory_resolver::system_conf::read_system_conf().map_err(|e| {
            tracing::warn!(error = %e, "dns system conf");
            net(10)
        })?;
        let mut servers = Vec::new();
        for ns in conf.name_servers() {
            let port = ns.connections.first().map(|c| c.port).unwrap_or(53);
            let addr = SocketAddr::new(ns.ip, port);
            if !servers.contains(&addr) {
                servers.push(addr);
            }
        }
        if servers.is_empty() {
            return Err(net(10));
        }
        Ok(Dns::with_servers(servers))
    }
    pub(crate) fn with_servers(servers: Vec<SocketAddr>) -> Dns {
        let l = Limits::for_target(Target::Dns);
        Dns {
            servers,
            per_server: l.connect,
            total: l.total,
        }
    }
    #[cfg(test)]
    pub(crate) fn with_timeouts(mut self, per_server: Duration, total: Duration) -> Dns {
        self.per_server = per_server;
        self.total = total;
        self
    }

    fn build_query(name: &Name, rt: RecordType) -> Result<(u16, Vec<u8>), Event> {
        let mut m = Message::query();
        m.metadata.recursion_desired = true;
        m.add_query(Query::query(name.clone(), rt));
        let id = m.metadata.id;
        Ok((id, m.to_vec().map_err(|_| net(10))?))
    }

    fn udp_once(server: SocketAddr, wire: &[u8], wait: Duration) -> std::io::Result<Vec<u8>> {
        let bind: SocketAddr = if server.is_ipv4() {
            "0.0.0.0:0".parse().unwrap()
        } else {
            "[::]:0".parse().unwrap()
        };
        let sock = UdpSocket::bind(bind)?;
        sock.set_read_timeout(Some(wait))?;
        sock.send_to(wire, server)?;
        let mut buf = vec![0u8; 4096];
        let (n, _) = sock.recv_from(&mut buf)?;
        buf.truncate(n);
        Ok(buf)
    }

    fn tcp_once(server: SocketAddr, wire: &[u8], wait: Duration) -> std::io::Result<Vec<u8>> {
        let mut s = TcpStream::connect_timeout(&server, wait)?;
        s.set_read_timeout(Some(wait))?;
        s.set_write_timeout(Some(wait))?;
        let len = (wire.len() as u16).to_be_bytes();
        s.write_all(&len)?;
        s.write_all(wire)?;
        let mut lb = [0u8; 2];
        s.read_exact(&mut lb)?;
        let mut buf = vec![0u8; u16::from_be_bytes(lb) as usize];
        s.read_exact(&mut buf)?;
        Ok(buf)
    }

    /// 1つの問い合わせ。サーバーを順に、切り詰めなら TCP。戻りは（解いた応答、生データ）。
    fn ask(
        &self,
        name: &Name,
        rt: RecordType,
        started: Instant,
    ) -> Result<(Message, Vec<u8>), Event> {
        let (id, wire) = Self::build_query(name, rt)?;
        let mut last = net(8);
        for server in &self.servers {
            let left = self
                .total
                .checked_sub(started.elapsed())
                .ok_or_else(|| net(8))?;
            let wait = left.min(self.per_server);
            let raw = match Self::udp_once(*server, &wire, wait) {
                Ok(r) => r,
                Err(e) => {
                    tracing::info!(server = %server, error = %e, "dns udp");
                    last = net(8);
                    continue;
                }
            };
            let Ok(msg) = Message::from_vec(&raw) else {
                last = net(7);
                continue;
            };
            if msg.metadata.id != id {
                last = net(7);
                continue;
            }
            if msg.metadata.truncation {
                let left = self
                    .total
                    .checked_sub(started.elapsed())
                    .ok_or_else(|| net(8))?;
                match Self::tcp_once(*server, &wire, left.min(self.per_server)) {
                    Ok(raw2) => {
                        if let Ok(m2) = Message::from_vec(&raw2) {
                            return Ok((m2, raw2));
                        }
                    }
                    Err(_) => {
                        last = net(8);
                        continue;
                    }
                }
            }
            return Ok((msg, raw));
        }
        Err(last)
    }

    fn collect(answer: &mut DnsAnswer, msg: &Message) {
        for r in &msg.answers {
            match &r.data {
                RData::A(a) => answer.a.push(IpAddr::V4(a.0)),
                RData::AAAA(a) => answer.aaaa.push(IpAddr::V6(a.0)),
                RData::PTR(p) => answer
                    .ptr
                    .push(p.0.to_utf8().trim_end_matches('.').to_string()),
                _ => {}
            }
        }
    }

    /// A と AAAA。どちらも無ければ NET-007。
    pub fn resolve(&self, name: &str) -> Result<DnsAnswer, Event> {
        let n = Name::from_utf8(name).map_err(|_| net(7))?;
        let started = Instant::now();
        let mut out = DnsAnswer::default();
        let mut nx = false;
        for rt in [RecordType::A, RecordType::AAAA] {
            let (msg, raw) = self.ask(&n, rt, started)?;
            if msg.metadata.response_code == ResponseCode::NXDomain {
                nx = true;
            }
            Self::collect(&mut out, &msg);
            out.raw.push(raw);
        }
        if out.a.is_empty() && out.aaaa.is_empty() {
            tracing::info!(name, nxdomain = nx, "dns no answer");
            return Err(net(7));
        }
        Ok(out)
    }

    /// 逆引き（PTR）。無ければ NET-007。
    pub fn reverse(&self, ip: IpAddr) -> Result<DnsAnswer, Event> {
        let n = Name::from(ip);
        let started = Instant::now();
        let (msg, raw) = self.ask(&n, RecordType::PTR, started)?;
        let mut out = DnsAnswer::default();
        Self::collect(&mut out, &msg);
        out.raw.push(raw);
        if out.ptr.is_empty() {
            return Err(net(7));
        }
        Ok(out)
    }
}
