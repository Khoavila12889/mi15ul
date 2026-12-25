# Android Debug Dashboard

Ứng dụng desktop tiếng Việt để theo dõi thiết bị Android, đọc Logcat, cài APK và sao lưu thư mục trên Windows hoặc macOS. Dashboard dùng Rust và egui, kết nối với điện thoại hoặc máy ảo qua ADB. Riêng **Thông báo Wi-Fi** nhận dữ liệu qua mạng nội bộ và có thể chạy khi tắt gỡ lỗi USB.

[Tải bản phát hành](https://github.com/Khoavila12889/mi15ul/releases) · [Hướng dẫn PDF](docs/Huong_Dan_Su_Dung_Android_Dashboard.pdf) · [Hướng dẫn HTML](docs/huong_dan_su_dung.html) · [Giấy phép MIT](LICENSE)

![Giao diện Android Debug Dashboard](screenshot1.png)

## Bắt đầu nhanh

1. Tải bản phù hợp với hệ điều hành từ trang phát hành của **Khoavila12889/mi15ul**. Nếu chưa có gói phù hợp, [biên dịch từ mã nguồn](#build).
2. Cài [Android SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools). Thêm thư mục chứa `adb` vào `PATH`, sau đó mở lại terminal và Dashboard.
3. Trên điện thoại, bật **Tùy chọn nhà phát triển → Gỡ lỗi USB**. Kết nối bằng cáp truyền dữ liệu, mở khóa màn hình và xác nhận khóa RSA của máy tính bạn tin cậy. Với máy ảo, khởi động máy ảo trước.
4. Kiểm tra kết nối trong PowerShell hoặc Terminal.

```sh
adb version
adb devices -l
```

5. Khi trạng thái là `device`, mở Dashboard và chọn đúng số sê-ri. Vào **Tổng quan** để kiểm tra RAM và dung lượng, sau đó thử **Công cụ → Chẩn đoán & Phát triển → Pin** để tạo báo cáo đầu tiên.

**Kiểm tra bản tải Windows.** Nếu bản phát hành có tệp `.sha256`, chạy lệnh sau trong thư mục tải xuống và đối chiếu giá trị Hash với tệp đi kèm.

```powershell
Get-FileHash -Algorithm SHA256 -Path .\android-dashboard-*.exe
```

### Cần cài thêm gì?

| Nhu cầu | Thành phần cần có |
| --- | --- |
| Theo dõi, đọc log, sao lưu, quản lý ứng dụng | ADB có quyền truy cập thiết bị |
| Chiếu và điều khiển màn hình | [scrcpy](https://github.com/Genymobile/scrcpy/releases) cài riêng và ADB |
| Làm việc ở chế độ bootloader | Fastboot trong Platform-Tools và driver tương ứng trên Windows |
| Nhận thông báo qua Wi-Fi | Thiết bị gửi HTTP và máy tính có thể kết nối qua mạng LAN |
| Phân tích lỗi bằng AI | CLI đã cấu hình hoặc dịch vụ API tương thích |
| Biên dịch | Rust 1.88.0 theo `rust-toolchain.toml` và công cụ liên kết của hệ điều hành |

Trong **Công cụ → Đường dẫn công cụ**, chọn tệp thực thi ADB, Fastboot hoặc scrcpy nếu cần chỉ định bản cài riêng. Nên giữ ADB trong `PATH` để các chức năng khác và terminal cũng tìm thấy lệnh.

## Bảy tab chính

Hướng dẫn mô tả mã nguồn đang phát triển. Nếu bản phát hành bạn dùng chưa có tab **Thông báo Wi-Fi**, hãy bỏ qua phần thiết lập bộ nhận bên dưới.

| Tab | Công việc thường dùng |
| --- | --- |
| **Tổng quan** | Chọn thiết bị, theo dõi RAM, lưu trữ, mạng và lưu lượng |
| **Log & Lỗi** | Đọc Logcat, xem lỗi và phân tích bằng Insight |
| **Ứng dụng** | Xem danh sách gói, quản lý ứng dụng và cài APK từ máy tính |
| **HyperOS** | Kiểm tra thiết lập thông báo, ngôn ngữ, theme và ứng dụng hệ thống trên máy Xiaomi |
| **Thông báo Wi-Fi** | Nhận thông báo do điện thoại chuyển tiếp qua HTTP |
| **Flash & Khóa** | Làm việc với ROM gốc và trạng thái bootloader qua Fastboot |
| **Công cụ** | Chiếu màn hình, thu báo cáo, sao lưu, truyền thư mục và dọn media Zalo |

## Các quy trình thường dùng

### Tìm nguyên nhân ứng dụng bị lỗi

1. Chọn thiết bị và mở **Log & Lỗi** trước khi tái hiện sự cố.
2. Ghi lại thời điểm xảy ra lỗi và tên gói. Tìm dòng ngoại lệ, tiến trình liên quan và phần `Caused by` nếu có.
3. Trong **Công cụ**, nhập tên gói, ví dụ `com.android.settings`, rồi chọn **Kiểm tra quyền / ứng dụng**. Có thể thu thêm báo cáo CPU, RAM, pin, bộ nhớ trong hoặc danh sách ứng dụng.
4. Với báo cáo dài, giao diện chỉ xem trước 512 KiB đầu. Mở đường dẫn log trong kết quả để đọc phần còn lại. Nếu ADB hết thời gian chờ, file có thể chỉ chứa dữ liệu thu được trước khi lệnh dừng.

### Đối chiếu bản dịch APK với Craft Anything

Trong **Công cụ → Việt hóa APK**, chọn một APK, kiểm tra đường dẫn CLI, MTZ và JAR rồi nhấn **Phân tích và lưu JSON**. Cần Python 3 và Craft Anything CLI. Trên Windows x64, giải nén [bản portable 0.7.0](https://github.com/storytold/craft-anything/releases/tag/v0.7.0) vào `tools/` hoặc chọn đường dẫn CLI trong bảng. Để kiểm tra chéo, cài Java và đặt `JADX_MCP_JAR` trỏ tới JAR của JADX Headless MCP hoặc nhập đường dẫn trong giao diện.

Dashboard dùng `android-resources-read --deep` cho từng lần đọc cục bộ. Báo cáo trong `reports/` liệt kê khóa mặc định chưa có bản riêng trong `vi`, `vi-rVN` hoặc module MTZ ban ngày. Chuỗi mặc định có thể đã là tiếng Việt. Bảng chuỗi của Craft giới hạn 5.000 mục mỗi locale. Kết quả không bao gồm APK tách rời, theme ban đêm hay văn bản tải từ máy chủ. Công cụ không sửa APK hoặc tự áp dụng theme.

### Cấu hình Insight

Trong bảng Insight, mở phần cấu hình và chọn một phương thức.

| Phương thức | Cấu hình |
| --- | --- |
| Codex CLI | Cài CLI và đăng nhập bằng tài khoản của bạn |
| OpenCode CLI | Cài CLI, đăng nhập và chọn model khả dụng |
| HTTP | Nhập URL cơ sở, model và khóa API nếu dịch vụ yêu cầu |

Với HTTP, ứng dụng gửi yêu cầu đến `{base_url}/chat/completions`. Nếu dịch vụ dùng tiền tố `/v1`, đưa tiền tố vào URL cơ sở và tránh nhập lặp `/chat/completions`.

Insight là tùy chọn. Khi dùng dịch vụ bên ngoài, nội dung lỗi có thể được gửi đến nhà cung cấp. CLI chạy trên máy vẫn có thể gọi dịch vụ từ xa. Kiểm tra dữ liệu nhạy cảm trước khi bật phân tích và bảo vệ lịch sử yêu cầu, phản hồi trên máy.

### Cài APK và quản lý ứng dụng

- Trong **Ứng dụng**, chọn APK từ nguồn tin cậy, kiểm tra thiết bị đích rồi bắt đầu cài. Nếu cập nhật thất bại, kiểm tra chữ ký, phiên bản và kiến trúc APK trước khi cân nhắc gỡ bản cũ.
- Gỡ gói cho **user 0** tác động đến người dùng chính. Chỉ có thể khôi phục bằng cơ chế `install-existing` khi Android vẫn giữ gói trên thiết bị. Dữ liệu cũ có thể không khôi phục được.
- Tránh gỡ launcher, bàn phím đang dùng hoặc dịch vụ hệ thống khi chưa có phương án phục hồi.

### Sao lưu và truyền thư mục

Trong **Công cụ**, chọn chiều truyền, thư mục trên điện thoại và thư mục trên máy tính. Kiểm tra lại đích trước khi tải lên để tránh ghi đè tệp trùng tên.

- **Điện thoại → máy tính** tạo thư mục `backup-<timestamp>-<process>/` trong thư mục đích.
- **Máy tính → điện thoại** cần quyền ghi vào đường dẫn đích của Android.
- Manifest JSON chuyển từ `incomplete` sang `completed` khi ADB báo thành công. Hãy mở thử các tệp quan trọng trước khi xóa bản gốc. Trạng thái hoàn tất chưa xác nhận checksum từng tệp.

Phạm vi sao lưu chỉ gồm thư mục ADB đọc được. Dữ liệu riêng của ứng dụng và ảnh hệ thống có thể nằm ngoài phạm vi này.

### Dọn ảnh và video Zalo

Mở **Công cụ**, quét thư mục `/sdcard/Android/data/com.zing.zalo`, chọn loại media và mốc tuổi tệp. Có thể đổi bộ lọc trên kết quả đã quét. Mốc thời gian dựa vào **ngày sửa đổi tệp**, có thể khác ngày gửi tin nhắn.

Sao lưu media cần giữ trước khi xác nhận. **Dừng sau đợt hiện tại** chỉ ngăn các đợt tiếp theo. Tệp đã xóa không tự phục hồi. Xem [phạm vi và cơ chế kiểm tra trước khi xóa](ZALO_CLEANUP.md).

### Chiếu màn hình

Chọn thiết bị, vào **Công cụ → Mở scrcpy**. Dùng **Dừng scrcpy** khi kết thúc. Nếu cửa sổ đóng ngay, kiểm tra đường dẫn thực thi và log scrcpy trong thư mục báo cáo. Xem thêm [tài liệu công cụ nâng cao](ADVANCED_TOOLS.md).

### Nhận thông báo qua Wi-Fi

1. Mở **Thông báo Wi-Fi** trên máy tính. Bật yêu cầu token, đặt token riêng và khởi động bộ nhận. Cổng mặc định là `8765`.
2. Trên điện thoại, cấu hình ứng dụng chuyển tiếp như Tasker hoặc MacroDroid để gửi `POST` đến địa chỉ LAN hiển thị trên Dashboard, ví dụ `http://192.168.1.20:8765/notify`. Thay địa chỉ ví dụ bằng IP máy tính.
3. Đặt header `X-Auth-Token` trùng với token đã cấu hình. Bộ nhận hỗ trợ JSON, form và văn bản thuần. Thử với nội dung giả trước khi chuyển tiếp thông báo thật.

Ví dụ phần thân JSON

```json
{"title":"Kiểm tra kết nối","text":"Đã nhận thông báo thử"}
```

Mặc định tính năng yêu cầu token đang tắt. HTTP truyền nội dung và token dưới dạng rõ. Chỉ dùng trên LAN tin cậy, giới hạn tường lửa cho mạng riêng và tránh chuyển tiếp OTP hoặc thông báo ngân hàng. Tắt bộ nhận khi không sử dụng.

### HyperOS và Flash

**HyperOS** có các tùy chọn xử lý thông báo chậm, thay đổi locale, áp dụng theme MTZ và quản lý gói cho user 0. Ghi lại cấu hình ban đầu, thay đổi từng mục rồi kiểm tra sau khi khởi động lại. Mức hỗ trợ phụ thuộc model và bản ROM. Không có bảo đảm ứng dụng ngân hàng hay VNeID sẽ hoạt động sau khi thay đổi hệ thống.

**Flash & Khóa** có thể xóa dữ liệu hoặc khiến máy không khởi động. Trước khi thao tác, sao lưu ra máy tính, kiểm tra mã thiết bị, vùng ROM và hướng dẫn của nhà sản xuất. Chỉ cân nhắc khóa bootloader khi đã xác minh máy chạy firmware gốc tương thích và các phân vùng cần thiết còn nguyên bản. Nếu chưa xác định được tình trạng máy, dừng trước bước ghi hoặc khóa.

## Cấu hình và dữ liệu cục bộ

| Hệ điều hành | Thư mục cấu hình | Thư mục dữ liệu |
| --- | --- | --- |
| Windows | `%APPDATA%\android-dashboard` | `%LOCALAPPDATA%\android-dashboard` |
| macOS | `~/Library/Application Support/android-dashboard` | `~/Library/Application Support/android-dashboard` |

| Vị trí tương đối | Nội dung |
| --- | --- |
| Cấu hình · `layout.json`, `ui-state.json` | Bố cục và trạng thái giao diện |
| Cấu hình · `advanced-tools.json` | Đường dẫn công cụ |
| Cấu hình · `insight.json` | Thiết lập nhà cung cấp AI |
| Dữ liệu · `reports/` | Báo cáo chẩn đoán và log công cụ |
| Dữ liệu · `wifi-noti-config.json`, `wifi-notifications.jsonl` | Cấu hình bộ nhận và lịch sử thông báo Wi-Fi |
| Dữ liệu · `logs/insight.jsonl` | Lịch sử yêu cầu, phản hồi và lỗi Insight |
| Dữ liệu · `audit/audit-<serial>.jsonl` | Nhật ký thao tác theo thiết bị |

Giao diện dùng [từ điển tiếng Việt nhúng sẵn](crates/android-dashboard/assets/i18n/vi.json). Để tùy chỉnh, tạo `i18n/vi.json` cạnh tệp thực thi, giữ nguyên các biến như `{serial}` và `{path}`, rồi khởi động lại.

Không đưa khóa API, token, bản sao lưu, số sê-ri hoặc nội dung thông báo cá nhân lên Git. Khi gửi báo lỗi, chỉ đính kèm đoạn log đã che thông tin riêng tư.

## Khắc phục sự cố

| Hiện tượng | Cách kiểm tra |
| --- | --- |
| Không tìm thấy ADB | Chạy `where.exe adb` trên Windows hoặc `command -v adb` trên macOS. Mở lại ứng dụng sau khi sửa `PATH` |
| `unauthorized` | Mở khóa điện thoại, kiểm tra hộp thoại cấp quyền RSA và kết nối lại |
| `offline` hoặc danh sách trống | Đổi cáp, cổng USB, kiểm tra driver. Khi không còn tác vụ ADB đang chạy, thử `adb kill-server` rồi `adb start-server` |
| Nhiều thiết bị | Đối chiếu sê-ri với `adb devices -l` trước khi thực hiện thao tác |
| Fastboot không thấy máy | Kiểm tra chế độ bootloader, driver và kết quả `fastboot devices` |
| Sao lưu hoặc quét Zalo báo từ chối truy cập | Kiểm tra quyền ADB với thư mục đã chọn. Một số ROM hạn chế truy cập `Android/data` |
| Không nhận thông báo | Kiểm tra IP, cổng, token, tường lửa và chế độ cô lập thiết bị của mạng Wi-Fi |
| Insight trả lỗi | Kiểm tra phiên đăng nhập CLI, model, URL cơ sở và quyền sử dụng dịch vụ |

<a id="build"></a>

## Biên dịch từ mã nguồn

Cài Git và [rustup](https://rustup.rs/). Trên Windows dùng Visual Studio Build Tools với **Desktop development with C++** và Windows SDK. Trên macOS cài Xcode Command Line Tools. Chạy từ thư mục chứa `Cargo.toml` của workspace.

```sh
git clone https://github.com/Khoavila12889/mi15ul.git
cd mi15ul
rustup show
cargo run --locked -p android-dashboard
```

Để tạo bản tối ưu, chạy

```sh
cargo build --release --locked -p android-dashboard
```

Kết quả mặc định là `target/release/android-dashboard.exe` trên Windows hoặc `target/release/android-dashboard` trên macOS. Khi truyền `--target`, Cargo thêm thư mục tên target vào giữa `target/` và `release/`.

### Cấu trúc workspace

| Đường dẫn | Vai trò |
| --- | --- |
| [adb-client](crates/adb-client) | Giao tiếp ADB, xử lý đầu ra và thao tác thiết bị |
| [ai-insight](crates/ai-insight) | Phân tích log bằng CLI hoặc HTTP |
| [android-dashboard](crates/android-dashboard) | Ứng dụng desktop, giao diện egui và điều phối tác vụ |
| [src/panels](crates/android-dashboard/src/panels) | Các bảng chức năng, hộp thoại và công cụ |
| [src/tabs.rs](crates/android-dashboard/src/tabs.rs) | Khai báo tab và ánh xạ nhãn giao diện |
| [docs](docs) | Tài liệu sử dụng |
| [.github/workflows](.github/workflows) | Kiểm tra mã và đóng gói bản phát hành |

### Kiểm thử và phát hành

```sh
cargo fmt --all -- --check
cargo build --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Để kiểm tra riêng module Công cụ, chạy `cargo test --locked -p android-dashboard advanced_tools`. Sau khi sửa giao diện, kiểm tra thêm các trạng thái chưa kết nối, đã chọn thiết bị và mất kết nối giữa tác vụ.

[Workflow phát hành](.github/workflows/release.yml) chạy với tag dạng `v*` và kiểm tra phiên bản khớp với workspace. Các target gồm Windows x64, macOS Intel và Apple Silicon. Bước đóng gói Windows tạo tệp thực thi, SHA-256 và manifest cập nhật OTA.

## Dashboard Việt hoá (theme-companion)

APK Android `theme-companion/` giữ tiếng Việt HyperOS bằng theme MTZVN/MTZVN 2027. Trạng thái bảo trì, cơ chế nạp theme qua PC, việc đã làm/chưa làm và hướng nghiên cứu tiếp ghi ở [theme-companion/README.md mục 10](theme-companion/README.md#trang-thai-bao-tri).

## Đóng góp và giấy phép

Đọc [hướng dẫn đóng góp](CONTRIBUTING.md) và [chính sách bảo mật](SECURITY.md). Khi báo lỗi, ghi rõ phiên bản Dashboard, hệ điều hành máy tính, model điện thoại, phiên bản Android hoặc ROM, kết quả mong đợi và các bước tái hiện.

Dự án phát triển từ [Android Dashboard của Gunnar Karlsson](https://github.com/GunnarKarlsson/android-dashboard). Copyright © 2026 Gunnar Karlsson. Phân phối theo [MIT](LICENSE).

Giao diện sử dụng JetBrains Mono Nerd Font theo SIL Open Font License và biểu tượng Font Awesome Free theo CC BY 4.0.
