//! Wi-Fi setup on the device: the panel with the networks in range, and
//! the keyboard that takes a network's password.

mod icons;
pub mod panel;
pub mod password;

pub use panel::WifiPage;
pub use password::PasswordPage;
