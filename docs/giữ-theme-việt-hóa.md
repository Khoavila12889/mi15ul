# Giữ Theme Việt Hóa Không Bị Reset

## Cơ chế theme China và thời gian giữ tiếng Việt

### Cơ chế hoạt động của theme China (ROM gốc)

ROM China gốc sử dụng cơ chế **mốc boot + 30 phút** để kiểm soát theme:

1. Khi boot máy, hệ thống load theme mặc định (tiếng Anh)
2. Sau **30 phút kể từ boot**, theme Việt hóa từ MTZ bắt đầu có hiệu lực
3. Theme Việt hóa sẽ giữ được trong chu kỳ **8 tiếng** tiếp theo
4. Hết 8 tiếng, hệ thống reset theme về mặc định (tiếng Anh)
5. Quy trình lặp lại: sau 30 phút từ boot + chu kỳ 8 tiếng

### Thời gian giữ tiếng Việt thực tế

- **Sau 14:47** (mốc boot + 30 phút đã qua): Áp dụng lại sẽ giữ tiếng Việt khoảng **6.5 – 12.5 tiếng**
- **Trước mốc 30 phút sau boot**: Cần đợi 30 phút để theme có hiệu lực

### Scope ảnh hưởng

| Thành phần | Thời gian giữ | Ghi chú |
|------------|---------------|---------|
| **Cài đặt (Settings)** | 6.5 – 12.5 tiếng | Reset theo chu kỳ 8 tiếng |
| **Toàn bộ app ngoài** (Zalo, FB, Google, Ngân hàng...) | **Vĩnh viễn** | Không bị reset |
| **Màn hình khóa, đồng hồ** | 6.5 – 12.5 tiếng | Theo chu kỳ theme |
| **Thanh trạng thái** | 6.5 – 12.5 tiếng | Theo chu kỳ theme |

---

## Giải pháp giữ theme ổn định (ROM China gốc - Đã khóa Bootloader)

### Giải pháp 0 (Tự động trong Tool): Khóa cứng Locale ActivityManager + Đóng băng Chủ đề + MTZ 28–30 Module

Tool đã tự động xử lý 4 nguyên nhân chính khiến giao diện **Cài đặt (Settings)** quay về Tiếng Anh sau một thời gian:

1. **Khóa cấu hình ngôn ngữ bền vững (`IActivityManager.updatePersistentConfiguration` + `userSetLocale = true`):**
   - Chỉ ghi `settings put system system_locales` không cập nhật `mGlobalConfiguration` trong `system_server`, dẫn đến khi đổi chế độ Sáng/Tối, xoay màn hình hoặc `com.android.settings` khởi động lại, hệ thống tự đẩy `en-US` đè lại Cài đặt.
   - Tool chạy helper `system-locale.jar` qua `app_process` (và xóa ngay file tạm) để khóa `userSetLocale = true` trực tiếp trong `ActivityManagerService`, kết hợp `cmd locale set-app-locales com.android.settings --locales vi-VN,en-US`.
2. **Đóng băng `com.android.thememanager` sau khi áp Theme (Mặc định BẬT):**
   - Trên ROM China gốc, alarm `miui.intent.action.CHECK_TIME_UP` phát ở mốc `boot + 30 phút` và mỗi `8 tiếng` để gọi `com.android.thememanager` xóa `/data/system/theme/com.android.settings`.
   - Khi bật **Đóng băng app Chủ đề** (`pm disable-user --user 0 com.android.thememanager` + `app_hibernation` + chặn AppOps `RUN_ANY_IN_BACKGROUND`, `WAKE_LOCK`, `AUTO_START 10008`), `com.android.thememanager` không thể nhận broadcast `CHECK_TIME_UP` để tự xóa overlay Cài đặt.
   - Khi cần nạp hoặc đổi theme mới, tool **tự động mở khóa lại** `com.android.thememanager` trước khi nạp.
3. **Chuẩn hóa Metadata `.mrm` cho HyperOS 3 / HyperOS 4:**
   - Gán đầy đủ `miuiAdapterVersion: "3.3"`, `platform: 17`, `isThirdParties: false` và đa ngôn ngữ (`vi_VN`, `en_US`, `zh_CN`, `fallback`) trên cả `meta/theme/<uuid>.mrm` và toàn bộ module con.
4. **Nâng cấp gói MTZ lên 28–30 module (hơn 24.500 chuỗi Tiếng Việt):**
   - Nâng cấp `com.android.settings` từ **972** lên **1.757** chuỗi Tiếng Việt, `com.miui.securitycenter` từ **545** lên **6.010** chuỗi, `com.android.systemui` từ **665** lên **2.649** chuỗi, và bổ sung 14 module hệ thống nhúng trong Cài đặt (`framework-res`, `com.xiaomi.account`, `com.miui.cloudservice`, `com.milink.service`, `com.miui.mishare.connectivity`, `com.mfashiongallery.emag`, `com.miui.passwords`, `com.miui.securityadd`, `com.miui.home`...).

### Giải pháp 1: Tắt Xiaomi Cloud sync cho theme

```
Cài đặt > Tài khoản Xiaomi & đồng bộ > Đồng bộ Xiaomi Cloud > Tắt "Chủ đề"
```

Hoặc qua ADB:
```bash
adb shell pm disable-user --user 0 com.miui.cloudservice
```

**Hiệu quả:** Cao | **Rủi ro:** Không có

### Giải pháp 2: Lock theme trong ứng dụng Chủ đề

Sau khi cài theme Việt hóa:
1. Mở **Ứng dụng Chủ đề (Themes)**
2. Vào **Đã cài đặt**
3. Chọn theme **MTZVN**
4. Nhấn **Khóa** (lock icon) nếu có

**Hiệu quả:** Trung bình | **Rủi ro:** Theme có thể bị update tự động

### Giải pháp 3: Backup theme đã nạp

Theme đã nạp nằm ở:
```
/sdcard/Android/data/com.android.thememanager/files/MIUI/theme/.data/
```

Backup folder này để phục hồi nếu bị reset:
```bash
adb pull /sdcard/Android/data/com.android.thememanager/files/MIUI/theme/.data/ ./theme-backup/
```

Khi reset, khôi phục lại:
```bash
adb push ./theme-backup/ /sdcard/Android/data/com.android.thememanager/files/MIUI/theme/.data/
adb shell chmod 0660 /sdcard/Android/data/com.android.thememanager/files/MIUI/theme/.data/meta/theme/*.mrm
```

**Hiệu quả:** Cao | **Rủi ro:** Cần backup định kỳ

### Giải pháp 4: Tự động nạp lại theme

Tạo script tự động kiểm tra và nạp lại theme nếu bị mất:

```bash
# Kiểm tra theme đã nạp
adb shell ls /sdcard/Android/data/com.android.thememanager/files/MIUI/theme/.data/meta/theme/

# Nếu không thấy file .mrm, nạp lại theme
android-dashboard --theme MTZOS4.mtz
```

**Hiệu quả:** Cao | **Rủi ro:** Cần script quản lý

---

## Giải pháp cấp hệ thống (Unlock Bootloader - Vĩnh viễn 100% Việt hóa)

Nếu muốn **Cài đặt hệ thống 100% tiếng Việt vĩnh viễn không bao giờ reset**, cần giải pháp cấp hệ thống:

### Giải pháp 5: Unlock Bootloader + ROM đã patch DRM

**Các ROM đã patch DRM:**
- **Xiaomi.eu ROM** - ROM cộng đồng EU đã patch DRM và Việt hóa sẵn
- **HyperOS Global** - ROM toàn cầu đã Việt hóa
- **ZK OS** - ROM Việt hóa chuyên sâu

**Quy trình:**
```bash
# 1. Unlock Bootloader (mất warranty, xóa dữ liệu)
adb reboot fastboot
fastboot oem unlock

# 2. Flash ROM đã patch DRM
fastboot flash system system.img
fastboot flash vendor vendor.img
fastboot flash product product.img

# 3. Reboot và cài thêm theme nếu cần
fastboot reboot
```

**Hiệu quả:** **100% vĩnh viễn** | **Rủi ro:** Mất warranty, cần unlock bootloader

### Giải pháp 6: Root + Magisk Module Overlay

Dùng Root + Magisk Module Overlay (đã tích hợp sẵn trong tab Việt Hóa của tool):

**Yêu cầu:**
- Unlock Bootloader
- Cài Magisk
- Cài Magisk Module Overlay đã tích hợp sẵn

**Magisk Module Overlay hoạt động:**
- Ghi đè resource `/system` tại runtime
- Không thay đổi hệ thống gốc
- An toàn hơn flash ROM nhưng vẫn giữ vĩnh viễn

**Quy trình:**
```bash
# 1. Root thiết bị bằng Magisk
# 2. Cài Magisk Module Overlay từ tool
# 3. Reboot và kích hoạt module
```

**Hiệu quả:** **100% vĩnh viễn** | **Rủi ro:** Cần root, có thể ảnh hưởng VNeID/Bank nếu không cẩn thận

---

## So sánh các giải pháp

| Giải pháp | Hiệu quả | Rủi ro | Yêu cầu | Ghi chú |
|-----------|---------|--------|---------|---------|
| **Tắt Xiaomi Cloud sync** | Cao | Không | Không | Phù hợp ROM China gốc |
| **Lock theme** | Trung bình | Thấp | Không | Bổ trợ thêm |
| **Backup theme** | Cao | Thấp | Không | Cần backup định kỳ |
| **Tự động nạp lại** | Cao | Thấp | Script | Tự động hóa |
| **ROM đã patch DRM** | **100% vĩnh viễn** | Mất warranty | Unlock BL | Giải pháp cấp hệ thống |
| **Root + Magisk** | **100% vĩnh viễn** | Có thể ảnh hưởng VNeID | Unlock BL + Root | Giải pháp cấp hệ thống |

---

## Khuyến nghị theo nhu cầu

### Nếu chỉ cần Việt hóa 6.5 – 12.5 tiếng cho Cài đặt:
- Sử dụng **ROM China gốc + khóa Bootloader**
- Tắt Xiaomi Cloud sync
- Nạp theme MTZOS4.mtz khi cần
- Các app ngoài vẫn giữ tiếng Việt vĩnh viễn

### Nếu cần Cài đặt 100% tiếng Việt vĩnh viễn:
- **Cách an toàn cho VNeID/Bank:** Unlock Bootloader + Flash ROM đã patch DRM (Xiaomi.eu / HyperOS Global / ZK OS)
- **Cách linh hoạt hơn:** Root + Magisk Module Overlay (cẩn thận với VNeID/Bank)

---

## Kiểm tra theme đã được áp dụng

```bash
# Kiểm tra theme đang hoạt động
adb shell cmd thememanager get-current-theme

# Kiểm tra file theme trong thư mục data
adb shell ls /sdcard/Android/data/com.android.thememanager/files/MIUI/theme/.data/

# Kiểm tra Cài đặt có tiếng Việt không
adb shell dumpsys activity services | grep -i "cài đặt"
```

---

## Ghi chú quan trọng về VNeID & Ngân hàng

- **ROM China gốc (đã khóa Bootloader):** **An toàn tuyệt đối** cho VNeID & Ngân hàng, pin tối ưu
- **Unlock Bootloader + ROM patch DRM:** Vẫn an toàn nếu chọn ROM uy tín (Xiaomi.eu, HyperOS Global)
- **Root + Magisk:** **Có thể ảnh hưởng** VNeID & Ngân hàng (hệ thống phát hiện root)
