use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct ConnectionCounts {
    total: usize,
    per_ip: HashMap<IpAddr, usize>,
}

#[derive(Clone, Default)]
pub struct WebSocketConnectionLimiter {
    counts: Arc<Mutex<ConnectionCounts>>,
}

pub struct WebSocketPermit {
    limiter: WebSocketConnectionLimiter,
    ip: IpAddr,
}

#[derive(Debug, Clone, Copy)]
pub struct WebSocketConnectionSnapshot {
    pub total: usize,
    pub distinct_ips: usize,
}

impl WebSocketConnectionLimiter {
    pub fn try_acquire(
        &self,
        ip: IpAddr,
        max_total: usize,
        max_per_ip: usize,
    ) -> Option<WebSocketPermit> {
        let mut counts = self
            .counts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let ip_count = counts.per_ip.get(&ip).copied().unwrap_or(0);
        if counts.total >= max_total.max(1) || ip_count >= max_per_ip.max(1) {
            return None;
        }
        counts.total += 1;
        *counts.per_ip.entry(ip).or_default() += 1;
        Some(WebSocketPermit {
            limiter: self.clone(),
            ip,
        })
    }

    pub fn snapshot(&self) -> WebSocketConnectionSnapshot {
        let counts = self
            .counts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        WebSocketConnectionSnapshot {
            total: counts.total,
            distinct_ips: counts.per_ip.len(),
        }
    }
}

impl Drop for WebSocketPermit {
    fn drop(&mut self) {
        let mut counts = self
            .limiter
            .counts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        counts.total = counts.total.saturating_sub(1);
        if let Some(value) = counts.per_ip.get_mut(&self.ip) {
            *value = value.saturating_sub(1);
            if *value == 0 {
                counts.per_ip.remove(&self.ip);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::WebSocketConnectionLimiter;
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn enforces_global_and_per_ip_connection_limits() {
        let limiter = WebSocketConnectionLimiter::default();
        let first_ip = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let second_ip = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2));
        let permit = limiter.try_acquire(first_ip, 2, 1).unwrap();
        assert!(limiter.try_acquire(first_ip, 2, 1).is_none());
        let second = limiter.try_acquire(second_ip, 2, 1).unwrap();
        assert!(limiter.try_acquire(second_ip, 2, 1).is_none());
        drop(permit);
        assert!(limiter.try_acquire(first_ip, 2, 1).is_some());
        drop(second);
    }
}
