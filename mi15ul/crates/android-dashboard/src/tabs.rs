//! Các tab chính của cửa sổ duy nhất.
//!
//! Mọi tính năng sống trong đúng một tab; nội dung tab render trọn trong
//! khung nội dung của tab đó thay vì mở cửa sổ nổi riêng.

use crate::i18n;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MainTab {
    Overview,
    Optimize,
    Logs,
    Apps,
    HyperOs,
    Flash,
    Tools,
}

impl MainTab {
    pub const ALL: [Self; 7] = [
        Self::Overview,
        Self::Optimize,
        Self::Logs,
        Self::Apps,
        Self::HyperOs,
        Self::Flash,
        Self::Tools,
    ];

    /// Tên định danh ổn định dùng khi lưu cấu hình.
    pub fn ident(self) -> &'static str {
        match self {
            MainTab::Overview => "Overview",
            MainTab::Optimize => "Optimize",
            MainTab::Logs => "Logs",
            MainTab::Apps => "Apps",
            MainTab::HyperOs => "HyperOs",
            MainTab::Flash => "Flash",
            MainTab::Tools => "Tools",
        }
    }

    pub fn from_ident(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|tab| tab.ident() == value)
    }

    /// Nhãn tab đã Việt hóa qua i18n tập trung.
    pub fn title(self) -> &'static str {
        match self {
            MainTab::Overview => i18n::t("tab.overview"),
            MainTab::Optimize => i18n::t("tab.optimize"),
            MainTab::Logs => i18n::t("tab.logs"),
            MainTab::Apps => i18n::t("tab.apps"),
            MainTab::HyperOs => i18n::t("tab.hyperos"),
            MainTab::Flash => i18n::t("tab.flash"),
            MainTab::Tools => i18n::t("tab.tools"),
        }
    }

    /// Ký hiệu tương thích hoàn toàn với JetBrainsMonoNerdFont (tránh emoji ô vuông).
    pub fn icon(self) -> &'static str {
        match self {
            MainTab::Overview => "◆",
            MainTab::Optimize => "◈",
            MainTab::Logs => "▸",
            MainTab::Apps => "▪",
            MainTab::HyperOs => "★",
            MainTab::Flash => "▶",
            MainTab::Tools => "≡",
        }
    }

    /// Mô tả ngắn hiển thị dưới tiêu đề trang.
    pub fn subtitle(self) -> &'static str {
        match self {
            MainTab::Overview => "Thiết bị, RAM, bộ nhớ và lưu lượng mạng",
            MainTab::Optimize => "Quét thiết bị, dọn rác & kiểm tra theo dõi Xiaomi",
            MainTab::Logs => "Logcat trực tiếp, lỗi và phân tích AI",
            MainTab::Apps => "Dọn dẹp ứng dụng và cài đặt APK",
            MainTab::HyperOs => "Sửa lỗi HyperOS China & Việt hóa",
            MainTab::Flash => "Flash ROM gốc & khóa bootloader",
            MainTab::Tools => "Wi-Fi Debug, công cụ nâng cao và sao lưu",
        }
    }
}

/// Tab con trong trang Ứng dụng.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppsSubTab {
    #[default]
    Cleanup,
    Apk,
}

/// Tab con trong trang Công cụ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolsSubTab {
    #[default]
    WifiAdb,
    Advanced,
    Backup,
}

/// Tab con trong trang Tối ưu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OptimizeSubTab {
    #[default]
    Scan,
    Junk,
    Xiaomi,
}
