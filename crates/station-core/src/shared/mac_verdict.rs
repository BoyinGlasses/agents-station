use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MacVerdict {
    Ok,
    Cozy,
    Tight,
    Swap,
    Runaway,
}

impl MacVerdict {
    pub fn as_key(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Cozy => "cozy",
            Self::Tight => "tight",
            Self::Swap => "swap",
            Self::Runaway => "runaway",
        }
    }
}

/// Exact my-office parity verdict key (`ok` | `critical` | `squeeze` | `swapLeft` | `disk` | `cpu`).
pub fn classify_parity_key(
    pressure: &str,
    ram_pct: f32,
    swap_mb: u64,
    disk_tight: bool,
    cpu_pct: f32,
    runaway_count: usize,
) -> &'static str {
    if pressure == "critical" || ram_pct >= 95.0 {
        "critical"
    } else if ram_pct >= 82.0 && swap_mb >= 512 {
        "squeeze"
    } else if swap_mb >= 2048 {
        "swapLeft"
    } else if disk_tight {
        "disk"
    } else if cpu_pct >= 85.0 || runaway_count > 0 {
        "cpu"
    } else {
        "ok"
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RamTip {
    pub id: String,
    pub level: String,
    pub title: String,
    pub detail: String,
    pub action: Option<String>,
    pub target: Option<String>,
}

pub fn classify_verdict(
    ram_pct: f32,
    swap_mb: u64,
    leak_count: usize,
    runaway_count: usize,
) -> MacVerdict {
    if runaway_count > 0 || (ram_pct >= 92.0 && swap_mb > 1024) || ram_pct >= 95.0 {
        MacVerdict::Runaway
    } else if swap_mb > 2048 || (ram_pct >= 82.0 && swap_mb > 512) {
        MacVerdict::Swap
    } else if ram_pct >= 75.0 || leak_count > 0 {
        MacVerdict::Tight
    } else if ram_pct >= 55.0 {
        MacVerdict::Cozy
    } else {
        MacVerdict::Ok
    }
}

pub fn verdict_summary_tips(
    verdict: MacVerdict,
    ram_pct: f32,
    swap_mb: u64,
    disk_tight: bool,
    locale: &str,
) -> Vec<RamTip> {
    let mut tips = Vec::new();
    match verdict {
        MacVerdict::Runaway => {
            let (title, detail) = match locale {
                "vi" => (
                    "Tiến trình ngốn CPU/RAM bất thường".to_owned(),
                    format!("RAM {ram_pct:.0}% · Swap {swap_mb} MB. Kiểm tra các tiến trình runaway bên dưới."),
                ),
                "th" => (
                    "ตรวจพบโปรเซสใช้ CPU/RAM สูงผิดปกติ".to_owned(),
                    format!("RAM {ram_pct:.0}% · Swap {swap_mb} MB ตรวจสอบโปรเซสที่ทำงานค้างด้านล่าง"),
                ),
                _ => (
                    "Runaway CPU or memory pressure detected".to_owned(),
                    format!("RAM {ram_pct:.0}% · Swap {swap_mb} MB. Inspect runaway processes below."),
                ),
            };
            tips.push(RamTip {
                id: "verdict:runaway".to_owned(),
                level: "high".to_owned(),
                title,
                detail,
                action: None,
                target: None,
            });
        }
        MacVerdict::Swap => {
            let (title, detail) = match locale {
                "vi" => (
                    format!("Đang dùng nhiều Swap ({swap_mb} MB)"),
                    "Đóng bớt cửa sổ IDE hoặc phiên Claude nhàn rỗi để giải phóng RAM.".to_owned(),
                ),
                "th" => (
                    format!("มีการใช้งาน Swap สูง ({swap_mb} MB)"),
                    "ปิดหน้าต่าง IDE หรือเซสชัน Claude ที่ไม่ได้ใช้งานเพื่อคืน RAM".to_owned(),
                ),
                _ => (
                    format!("Heavy swap activity ({swap_mb} MB)"),
                    "Close idle Claude sessions or extra IDE windows to reclaim memory.".to_owned(),
                ),
            };
            tips.push(RamTip {
                id: "verdict:swap".to_owned(),
                level: "mid".to_owned(),
                title,
                detail,
                action: None,
                target: None,
            });
        }
        MacVerdict::Tight => {
            let (title, detail) = match locale {
                "vi" => (
                    format!("RAM khá căng ({ram_pct:.0}%)"),
                    "Tắt bớt dev server không có kết nối hoặc dọn cache đĩa nếu cần.".to_owned(),
                ),
                "th" => (
                    format!("RAM ใกล้เต็ม ({ram_pct:.0}%)"),
                    "หยุด dev server ที่ไม่ได้ใช้งานหรือล้างแคชที่ไม่จำเป็น".to_owned(),
                ),
                _ => (
                    format!("Memory is getting tight ({ram_pct:.0}%)"),
                    "Stop unused dev servers or close idle windows to stay responsive.".to_owned(),
                ),
            };
            tips.push(RamTip {
                id: "verdict:tight".to_owned(),
                level: "mid".to_owned(),
                title,
                detail,
                action: None,
                target: None,
            });
        }
        MacVerdict::Cozy | MacVerdict::Ok => {}
    }

    if disk_tight {
        let (title, detail) = match locale {
            "vi" => (
                "Ổ hệ thống sắp đầy".to_owned(),
                "Còn dưới 15% dung lượng trống — chạy dọn cache bên dưới.".to_owned(),
            ),
            "th" => (
                "พื้นที่ดิสก์เหลือน้อย".to_owned(),
                "เหลือพื้นที่น้อยกว่า 15% — ล้างแคชด้านล่างได้".to_owned(),
            ),
            _ => (
                "System drive space is low".to_owned(),
                "Under 15% free disk space — review cleanup targets below.".to_owned(),
            ),
        };
        tips.push(RamTip {
            id: "verdict:disk".to_owned(),
            level: "high".to_owned(),
            title,
            detail,
            action: None,
            target: None,
        });
    }
    tips
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdict_classifies_ok_cozy_tight_swap_and_runaway() {
        assert_eq!(classify_verdict(40.0, 0, 0, 0), MacVerdict::Ok);
        assert_eq!(classify_verdict(62.0, 0, 0, 0), MacVerdict::Cozy);
        assert_eq!(classify_verdict(79.0, 0, 1, 0), MacVerdict::Tight);
        assert_eq!(classify_verdict(84.0, 1500, 0, 0), MacVerdict::Swap);
        assert_eq!(classify_verdict(70.0, 0, 0, 1), MacVerdict::Runaway);
        let tips = verdict_summary_tips(MacVerdict::Swap, 84.0, 1500, true, "vi");
        assert_eq!(tips.len(), 2);
        assert!(tips[0].title.contains("Swap"));
    }
}
