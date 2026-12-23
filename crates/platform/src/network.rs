//! Whether any network could carry a connection to Signal.

use std::net::IpAddr;

use nix::ifaddrs::{InterfaceAddress, getifaddrs};
use nix::net::if_::InterfaceFlags;

/// Loopback, link-local and unspecified addresses never reach Signal.
#[must_use]
pub const fn is_routable(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            !(address.is_loopback() || address.is_link_local() || address.is_unspecified())
        }
        IpAddr::V6(address) => {
            !(address.is_loopback() || address.is_unicast_link_local() || address.is_unspecified())
        }
    }
}

fn address_of(interface: &InterfaceAddress) -> Option<IpAddr> {
    let address = interface.address.as_ref()?;
    address
        .as_sockaddr_in()
        .map(|address| IpAddr::V4(address.ip()))
        .or_else(|| {
            address
                .as_sockaddr_in6()
                .map(|address| IpAddr::V6(address.ip()))
        })
}

/// When the system cannot say, a network is assumed, so that connecting is still attempted.
pub(crate) fn has_usable_network() -> bool {
    let Ok(mut interfaces) = getifaddrs() else {
        return true;
    };
    let carrying = InterfaceFlags::IFF_UP | InterfaceFlags::IFF_RUNNING;
    interfaces.any(|interface| {
        interface.flags.contains(carrying) && address_of(&interface).is_some_and(is_routable)
    })
}
