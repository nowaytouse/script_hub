//! DNS label operations shared by rule inputs, protection and projections.

/// Yield a name and its parent suffixes through the last label. The caller
/// owns normalization and decides which suffixes are eligible to match.
pub(crate) fn ancestors(host: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(host), |name| {
        name.split_once('.').map(|(_, tail)| tail)
    })
}

/// Check the ASCII, dotted host form used by the native domain-only exporters.
/// The source and client still decide whether public suffixes can be rules.
pub(crate) fn is_dotted_ascii_host(domain: &str) -> bool {
    domain.len() <= 253
        && domain.rsplit_once('.').is_some_and(|(_, suffix)| {
            suffix.bytes().all(|byte| byte.is_ascii_alphabetic()) || suffix.starts_with("xn--")
        })
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        })
}

/// Only accept a complete, single-question response to a zero-ID DoH query.
pub(crate) fn doh_response(bytes: &[u8]) -> Option<hickory_proto::op::Message> {
    use hickory_proto::{
        op::{Message, MessageType, OpCode},
        serialize::binary::{BinDecodable, BinDecoder},
    };
    if bytes.len() < 12 || bytes[3] & 0x40 != 0 {
        return None;
    }
    let mut decoder = BinDecoder::new(bytes);
    let message = Message::read(&mut decoder).ok()?;
    if !decoder.is_empty() {
        return None;
    }
    let header = message.metadata;
    if header.id != 0
        || header.message_type != MessageType::Response
        || header.op_code != OpCode::Query
        || header.truncation
        || header.checking_disabled
        || message.queries.len() != 1
    {
        return None;
    }
    Some(message)
}

pub(crate) fn public_ip(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_multicast()
                || v.is_broadcast()
                || o[0] == 0
                || o[0] >= 240
                || (o[0] == 100 && (64..=127).contains(&o[1]))
                || (o[0] == 192
                    && o[1] == 0
                    && ((o[2] == 0 && o[3] != 9 && o[3] != 10) || o[2] == 2))
                || (o[0] == 192 && o[1] == 88 && o[2] == 99)
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19 || (o[1] == 51 && o[2] == 100)))
                || (o[0] == 203 && o[1] == 0 && o[2] == 113))
        }
        IpAddr::V6(v) => {
            let segments = v.segments();
            // Limit to global-unicast allocation, rejecting transition and
            // special-purpose ranges whose routing may embed another address.
            segments[0] & 0xe000 == 0x2000
                && !(segments[0] == 0x2001 && segments[1] <= 0x01ff)
                && !(segments[0] == 0x2001 && segments[1] == 0x0db8)
                && segments[0] != 0x2002
                && !(segments[0] == 0x3fff && segments[1] <= 0x0fff)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_helpers_leave_normalization_and_suffix_scope_to_the_caller() {
        assert_eq!(
            ancestors("notexample.Example.test").collect::<Vec<_>>(),
            ["notexample.Example.test", "Example.test", "test"]
        );
        assert!(ancestors("localhost").eq(["localhost"]));
        assert!(is_dotted_ascii_host("_api.xn--bcher-kva.test"));
        assert!(!is_dotted_ascii_host("192.0.2.1"));
        assert!(!is_dotted_ascii_host("example..test"));
    }
}
