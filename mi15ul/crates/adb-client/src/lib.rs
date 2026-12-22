//! ADB client library for Android device communication.

pub mod adb;
mod app_storage;
pub mod apk;
pub mod apps;
mod background;
mod device;
mod device_list;
mod error;
mod logcat;
mod network;
mod protocols;
mod ram;
mod stats;
mod storage_breakdown;
mod storage_gauge;
pub mod transfer;
pub mod flash;
pub mod hyperos;
pub mod hyperos_noti;
pub mod hyperos_vi;
pub mod toolkit;
pub mod wifi;
mod xiaomi_data;

pub use adb::Adb;
pub use app_storage::{AppStoragePoller, AppStorageUpdate, PackageStorage};
pub use apps::{restore_package, uninstall_package};
pub use device::{DeviceInfo, DeviceState};
pub use device_list::{DeviceListJob, DeviceListUpdate};
pub use error::AdbError;
pub use logcat::{LogEntry, LogcatStream};
pub use network::{NetworkInterfaceStats, NetworkPoller, NetworkStats, NetworkUpdate};
pub use protocols::{AppTraffic, ProtocolPoller, ProtocolStats, ProtocolUpdate};
pub use ram::{RamPoller, RamUpdate};
pub use stats::MemoryStats;
pub use storage_breakdown::{
    StorageBreakdown, StorageBreakdownPoller, StorageBreakdownUpdate, StorageCategory,
    StorageOverview, fetch_storage_overview,
};
pub use storage_gauge::{StorageGaugePoller, StorageGaugeUpdate};
pub use wifi::{
    connect_wireless_device, disconnect_wireless_device, discover_mdns_services,
    enable_usb_to_wifi_adb, is_wireless_serial, load_saved_wifi_devices,
    open_wireless_debugging_on_phone, pair_and_connect_wireless_device,
    parse_host_port, remove_saved_wifi_device, save_wifi_device_entry,
    validate_pairing_code, MdnsService, SavedWifiDevice, WifiActionReport,
};
