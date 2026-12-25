# Dashboard Việt hóa 3.4

Ứng dụng Android hỗ trợ duy trì bản dịch tiếng Việt của **Cài đặt HyperOS** bằng theme MTZVN. Ứng dụng theo dõi tệp tài nguyên và có thể mở Chủ đề để thử áp lại theme khi người dùng đã bật Trợ năng. APK có sẵn MTZVN 2027.6 để xuất. Bản 2027.3 cần nhập riêng.

| Thông tin | Giá trị |
|---|---|
| Gói Android | `vn.dashboard.theme` |
| Phiên bản | 3.4 · versionCode 25 |
| Điểm vào | `vn.dashboard.theme.Main` |
| Android | minSdk 28, targetSdk 36, biên dịch với android-36 |
| Thiết bị đã kiểm tra cài đặt | Xiaomi 15 Ultra, HyperOS |
| Tệp theo dõi | Cài đặt, SystemUI và Thư viện trong `/data/system/theme/` |
| Bản hỗ trợ | MTZVN, MTZVN 2027.6 và MTZVN 2027.3 |
| Tệp cài đặt | `Dashboard-VietHoa.apk` |

**Kiểm chứng tới 3.4 (25/12/2026).** Theme 2027.6 đã áp thành công trên Xiaomi 15 Ultra khi nạp bằng Dashboard PC. Phục hồi tự động qua đêm **chưa** được chứng minh: sáng 25/12 app phát hiện thiếu tệp và tự mở Chủ đề nhưng bản 3.3 không tìm thấy nút Áp dụng; 3.4 sửa nhận diện nút và chờ log máy thật. Xem mục 10 để biết việc đã làm/chưa làm và [đối chiếu Pro Max](PRO-MAX.md).

## Mục lục

1. [Sử dụng trên điện thoại](#su-dung)
2. [Công nghệ và phạm vi mã nguồn](#cong-nghe)
3. [Cấu trúc thư mục](#cau-truc)
4. [Kiến trúc và vòng đời](#kien-truc)
5. [Quy tắc phát hiện và phục hồi](#quy-tac)
6. [Dữ liệu, quyền và riêng tư](#du-lieu)
7. [Build, ký và đóng gói](#build)
8. [Kiểm thử](#kiem-thu)
9. [Chẩn đoán và bảo trì](#chan-doan)
10. [Trạng thái bảo trì 25/12/2026: đã làm / chưa làm](#trang-thai-bao-tri)

<a id="su-dung"></a>
## 1. Sử dụng trên điện thoại

### Cài nhanh từ gói Windows

1. Đặt tiếng Việt làm ngôn ngữ chính. Mở khóa ứng dụng **Chủ đề** nếu trước đây đã đóng băng. Chọn đúng phiên bản trong Dashboard, áp dụng trong Chủ đề, mở trang chính Cài đặt và kiểm tra các nhãn tiếng Việt.
2. Giải nén toàn bộ gói Windows. Kết nối điện thoại đã cho phép gỡ lỗi USB hoặc ADB Wi-Fi. Mở `Cai-dat.cmd` để cài cập nhật và khởi động tiến trình theo dõi. Xác nhận cài đặt trên điện thoại nếu HyperOS yêu cầu.
3. Cho phép thông báo. Bật **Tự áp lại MTZVN** và mở **Quyền Trợ năng → Giữ Cài đặt tiếng Việt**. Chỉ bật khi đồng ý để Dashboard đọc nhãn và nhấn nút Áp dụng. Theme có thể đổi cả hình nền và biểu tượng.
4. Muốn theo dõi nền, bật thêm **Phục hồi qua đêm**. Kiểm tra dòng trạng thái trong **Nhật ký bảo vệ**. Nhấn **Kiểm tra lại** để xem máy có cho phép đọc trực tiếp hay cần ADB.
5. Có thể ngắt kết nối PC sau lần đo đầu. Sau reboot, chạy lại `Theo-doi.cmd` nếu APK không thể tự đọc tệp. Chạy lại sau khi đổi theme có chủ đích và xác nhận tệp mới đúng.

**Quan trọng** — Chọn phiên bản chỉ thay đổi mục tiêu. Với 2027.6, xuất từ APK và nạp bằng Dashboard PC (không Nhập trong Chủ đề — bị xác thực mạng bên thứ ba). Với 2027.3, giữ file đã nhập. Chạy lại Theo-doi.cmd bản hiện hành sau khi nhập hoặc khởi động lại máy. Đợi đồng bộ ID, mở bản đã chọn, nhấn Áp dụng và kiểm tra lại. Nếu APK thiếu quyền đọc, chờ báo cáo ADB tiếp theo (tối đa khoảng 5 phút).

| Mục đích | Thao tác |
|---|---|
| Chỉ kiểm tra tiếng Anh khi mở Cài đặt | Bật Tự áp lại và Trợ năng. Không cần theo dõi qua ADB cho riêng luồng này. |
| Theo dõi qua đêm | Bật cả hai công tắc, cấp Trợ năng và chạy bộ theo dõi để đồng bộ ID. |
| Tạm dừng dịch vụ foreground | Tắt Phục hồi qua đêm. Luồng nhận diện Cài đặt vẫn có thể hoạt động. |
| Dừng tiến trình shell | Chạy `Dung.cmd`. Tiến trình thoát ở lần kiểm tra phiên tiếp theo. |
| Dừng toàn bộ | Tắt hai công tắc, tắt quyền Trợ năng của Dashboard và chạy `Dung.cmd`. |
| Chỉ cài file APK | Cài được ứng dụng. APK đơn lẻ không tự khởi chạy script trên PC. |

<a id="cong-nghe"></a>
## 2. Công nghệ và phạm vi mã nguồn

| Lớp | Công nghệ và cách dùng |
|---|---|
| Ngôn ngữ | Java với `javac --release 11`, API Android gốc. |
| Giao diện | Android Views tạo bằng Java, ScrollView, LinearLayout, Switch, AlertDialog, Canvas, Path, GradientDrawable và RippleDrawable. Màu theo chế độ sáng/tối của hệ thống. |
| Theo dõi nền | Service foreground loại `specialUse`, NotificationChannel, Handler, AlarmManager, BroadcastReceiver. |
| Tệp và xử lý nền | `android.system.Os`, FileInputStream, MessageDigest SHA-1, executor một luồng và Handler trả kết quả về luồng chính. |
| Tương tác | AccessibilityService theo dõi Cài đặt và Chủ đề, Intent mở tài nguyên MTZVN. |
| Lưu cục bộ | SharedPreferences tên `monitor`, lịch sử cục bộ và tệp văn bản trong thư mục shell. |
| Công cụ PC | Windows PowerShell, Android Platform Tools, shell Android. Git Bash dùng để chạy kiểm thử shell trên Windows. |
| Biên dịch | Android SDK Build Tools 36.0.0, AAPT, javac, D8, zipalign, apksigner. |

Đây là mã nguồn APK và công cụ đồng hành. Không cần Gradle, Kotlin, Compose, Flutter, máy chủ, tài khoản hay thư viện giao diện bên ngoài. APK không yêu cầu root. Từ 3.3 có tích hợp thư viện Shizuku để mở khoá Trợ năng không cần PC (chưa test trên máy thật, xem mục 10) và có quyền Internet cho OTA. ADB Wi-Fi do PC và Android quản lý.

**Phạm vi bản nguồn ZIP.** Thư mục `theme-companion/` chứa toàn bộ mã APK, tài nguyên, script và kiểm thử. Gói nguồn không chứa khóa ký, thông tin điện thoại, APK Pro Max, Android SDK, chương trình Dashboard Windows hoặc toàn bộ dự án Rust. `LICENSE` ở gốc là tệp giấy phép của kho dự án. Các tệp ngoài gói cần cho từng thao tác được nêu ở mục 7.

<a id="cau-truc"></a>
## 3. Cấu trúc thư mục

```text
<gốc dự án>/
├── LICENSE
├── theme-companion/
│   ├── README.md               Tài liệu này
│   ├── AndroidManifest.xml     Phiên bản, quyền, activity, service, receiver
│   ├── Main.java               Điểm vào, thông báo, báo thức và nhận báo cáo
│   ├── Dashboard.java          Màn hình, công tắc, biểu tượng, trợ giúp, nhật ký
│   ├── Retention.java          Dịch vụ theo dõi foreground
│   ├── Probe.java              Đo tệp trực tiếp trong tiến trình APK
│   ├── Guard.java              Trợ năng, mở MTZVN, tìm nút Áp dụng
│   ├── Rules.java              Quy tắc thuần Java, không phụ thuộc Android
│   ├── RulesTest.java          Kiểm thử quy tắc và đọc lại lịch sử đo
│   ├── res/
│   │   ├── drawable/icon.xml   Biểu tượng ứng dụng dạng vector
│   │   ├── values/strings.xml  Mô tả dịch vụ Trợ năng
│   │   └── xml/guard.xml       Loại sự kiện và gói được theo dõi
│   ├── Build.ps1               Biên dịch, ký và xác minh APK
│   ├── Release.ps1             Đóng gói bản Windows gọn
│   ├── Package.ps1             Gói mở rộng kèm Dashboard PC và theme
│   ├── Monitor.ps1             Chọn thiết bị, cài, chạy và dừng shell
│   ├── watch.sh                Đo tệp trên điện thoại bằng quyền shell
│   └── test-watch.sh           Mô phỏng các trạng thái shell trên PC
├── tools/scrcpy/               ADB và hai DLL Windows, cung cấp riêng
└── target/                     Sinh ra khi build
    ├── theme-companion/        Lớp Java, DEX và APK trung gian
    └── release/                APK đã ký và gói phát hành
```

Trong kho đầy đủ, `crates/adb-client/src/hyperos_vi.rs` nhúng `watch.sh` bằng `include_str!`. Nếu sửa script, cần build lại chương trình Rust để bản EXE dùng nội dung mới. Gói Windows gọn dùng bản script rời.

<a id="kien-truc"></a>
## 4. Kiến trúc và vòng đời

```mermaid
flowchart TD
  PC[Monitor.ps1 trên PC] -->|ADB push và chạy| SH[watch.sh trên điện thoại]
  SH -->|Broadcast có quyền DUMP| R[Main.Report]
  U[Dashboard] --> M[Main]
  M --> F[Retention]
  M --> W[Main.Watch]
  B[Main.Boot] --> F
  B --> W
  F --> P[Probe]
  W --> P
  P -->|Khi đo được| R
  R --> S[(SharedPreferences monitor)]
  S --> U
  R -->|Thiếu tệp| G[Guard và Rules]
  A[Trang Cài đặt bằng tiếng Anh] --> G
  G -->|Đủ điều kiện| T[Chủ đề MTZVN]
  T -->|Đo lại tệp| P
```

### Luồng điều khiển

- **Main** tạo Dashboard, xin quyền thông báo từ Android 13 và đồng bộ dịch vụ khi quay lại ứng dụng. Giao diện làm mới dữ liệu lưu mỗi 5 giây khi đang hiển thị. Chu kỳ này không phải tần suất đọc tệp.
- **Retention** chỉ chạy khi bật cả hai công tắc. Dịch vụ tạo thông báo ID 51 trên kênh `retention`, kiểm tra lần đầu sau khoảng 5 giây, sau đó khoảng 5 phút một lần. Nếu dữ liệu mới dưới 270 giây, dịch vụ tận dụng kết quả đó. `START_STICKY` cho phép Android thử tạo lại dịch vụ. HyperOS vẫn có thể dừng hoặc trì hoãn.
- **Main.Watch** nhận báo thức `ELAPSED_REALTIME_WAKEUP` qua `setAndAllowWhileIdle` và đặt lại lịch khoảng 30 phút. Đây là báo thức không chính xác. Nếu dịch vụ đã dừng, ứng dụng cảnh báo người dùng mở lại Dashboard.
- **Main.Boot** xử lý `BOOT_COMPLETED` và `MY_PACKAGE_REPLACED`. Sau reboot, ứng dụng bỏ dữ liệu thời gian và bộ đếm cũ, giữ mẫu đã lưu, đặt lại lịch và thử khởi động dịch vụ nếu đã bật. Tiến trình shell ADB không tự khởi động lại.
- **Probe** đo tệp ở luồng nền theo bộ mẫu cố định của phiên bản đã chọn. Nếu một kết quả mới đã đến hoặc mẫu thay đổi trong lúc đọc, Probe bỏ kết quả cũ. Nếu ROM từ chối, Probe giữ kết quả ADB và ghi trạng thái chẩn đoán.
- **Guard** kiểm tra sau mở khóa và theo sự kiện UI. Dịch vụ chỉ đọc các nút hiển thị trong hai gói được cấu hình. Bỏ qua ô nhập và mật khẩu. Khi mở Chủ đề, dịch vụ tìm nhãn MTZVN và một nút Áp dụng duy nhất. Nếu không xác định được, người dùng nhận hướng dẫn kiểm tra thủ công.

<a id="quy-tac"></a>
## 5. Quy tắc phát hiện và phục hồi

### Hai nguồn đo

`watch.sh` quét metadata mỗi vòng và gửi ID theo hash gói nhập qua `local_1` (2027.6), `local_2` (2027.3). Báo cáo ADB gửi `sample` gồm ba mã SHA-1 phân cách bằng dấu hai chấm. APK quyết định kết quả theo Rules.SAMPLES. Mã trạng thái của shell chỉ mô tả riêng tệp Cài đặt trong phiên.

`Probe.java` đọc trực tiếp nếu Android cho phép. Giới hạn đọc là 8 MiB. Lỗi quyền, tệp không ổn định hoặc vượt giới hạn khiến phép đo trực tiếp không khả dụng. SHA-1 ở đây chỉ để so sánh nội dung, không xác thực tác giả hoặc chữ ký theme.

| Mã | Ý nghĩa | Hành vi |
|---|---|---|
| 0 | Khớp cả ba tệp của bản đã chọn | Xóa bộ đếm thử lại. |
| 1 | Thiếu hoặc rỗng | Đợi xác nhận lần hai trước khi thử phục hồi. |
| 2 | Nội dung thay đổi | Báo thay đổi. Không tự ghi đè tệp. |
| 3 | Không đọc được hoặc chưa có mẫu phù hợp | Kiểm tra nguồn dữ liệu và ADB. Lỗi đo trực tiếp không thay thế báo cáo shell còn dùng được. |
| 4 | Ngôn ngữ chính không phải tiếng Việt | Kiểm tra ngôn ngữ hệ thống. Script kiểm tra trường này khi tệp ở trạng thái 0. |

### Điều kiện tự áp

**Theo tệp.** Cần đủ hai công tắc, Trợ năng kết nối, đúng mã theme, ngôn ngữ chính là tiếng Việt, màn hình đang tương tác và đã mở khóa. Hai báo cáo thiếu liên tiếp phải cách nhau ít nhất 15 giây và báo cáo trước không quá 11 phút. Dữ liệu mới nhất cũng phải trong 11 phút. Script thường xác nhận sau 30 giây ở lần đầu mất tệp. Khi máy ngủ, lịch có thể trễ hơn.

**Theo giao diện.** Khi bật Tự áp lại và Trợ năng, Guard nhận diện trang chính của Cài đặt bằng tên lớp và tập nhãn. Nếu có dấu hiệu tiếng Việt, Guard ghi nhận. Nếu khớp quy tắc tiếng Anh trong `Rules.english()`, Guard thử mở MTZVN. Luồng này không phụ thuộc công tắc qua đêm.

Cả hai luồng dùng chung thời gian chờ 10 phút giữa các lần mở tự động. Riêng luồng theo tệp giới hạn hai lần thử mỗi đợt. Về trạng thái 0 sẽ đặt lại số lần thử. Bật/tắt công tắc qua đêm và reboot cũng đặt lại bộ đếm. Guard tìm nút trong khoảng 12 giây và thử đo lại sau 20 giây nếu thao tác nhấn thành công. Một lần nhấn thành công chưa xác nhận HyperOS đã áp theme. Nếu có hộp thoại bổ sung, người dùng cần xác nhận.

<a id="du-lieu"></a>
## 6. Dữ liệu, quyền và riêng tư

| Thành phần | Dữ liệu hoặc quyền |
|---|---|
| `SharedPreferences: monitor` | `auto`, `overnight` lưu lựa chọn. `state`, `time`, `direct`, `observed`, `local_1`, `local_2`, `probe` lưu phép đo. `misses`, `tries`, `attempt` điều phối thử lại. `warned`, `disconnected`, `last`, `events` phục vụ cảnh báo và nhật ký. |
| `POST_NOTIFICATIONS` | Hiển thị thông báo theo dõi và cảnh báo ID 7. |
| `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_SPECIAL_USE` | Cho phép khai báo dịch vụ có thông báo. Không tự cấp quyền đọc thư mục hệ thống. |
| `RECEIVE_BOOT_COMPLETED` | Nhận sự kiện khởi động để khôi phục lịch. |
| `BIND_ACCESSIBILITY_SERVICE` | Quyền bảo vệ dịch vụ Guard. Người dùng chủ động bật Trợ năng. Bộ lọc sự kiện chỉ gồm `com.android.settings` và `com.android.thememanager`. |
| `android.permission.DUMP` | Ràng buộc bên gửi broadcast đến Main.Report. Ứng dụng không xin cấp quyền DUMP. |
| `allowBackup=false` | Tắt cơ chế sao lưu ứng dụng tiêu chuẩn trong manifest. |

Nhật ký trong APK lưu tối đa 30 sự kiện mới nhất. Thư mục shell `/data/local/tmp/vn.dashboard.theme/` có các tệp sau.

| Tệp | Nội dung |
|---|---|
| `session`, `result` | Mã phiên và kết quả kiểm tra đầu ra để PC nhận đúng phiên. |
| `watch.sh`, `log` | Script đã đẩy lên máy và đầu ra của tiến trình. |
| `events.txt` | Tối đa 100 lần chuyển trạng thái, gồm Unix time, mã trạng thái và mã băm nếu có. |
| `history-24h.txt` | Nhật ký theo từng lần đo nếu chạy `-Day`. Tệp ghi nối nên có thể chứa nhiều phiên. |

Các tệp shell nằm ngoài vùng riêng của APK. Dừng theo dõi không xóa nhật ký. Không chia sẻ nguyên thư mục này nếu chưa rà soát thông tin thiết bị và mã phiên. Script hiện dùng người dùng Android chính, `--user 0`.

<a id="build"></a>
## 7. Build, ký và đóng gói

### Chuẩn bị trên Windows

Chạy các lệnh từ thư mục gốc có thư mục con `theme-companion`. Dùng Windows PowerShell, JDK có `java`, `javac`, `keytool` trên PATH và Android SDK. Môi trường đã thử dùng JDK 25.0.5, Android Platform 36 và Build Tools 36.0.0. Cần thêm Platform Tools cho ADB. Chỉ build APK thì không cần điện thoại, ADB hay Rust.

```powershell
$env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk"
java -version
javac -version
Test-Path "$env:ANDROID_HOME\platforms\android-36\android.jar"
Test-Path "$env:ANDROID_HOME\build-tools\36.0.0\lib\d8.jar"
Test-Path "$env:ANDROID_HOME\build-tools\36.0.0\lib\apksigner.jar"
Test-Path "$env:USERPROFILE\.android\debug.keystore"
```

Điều chỉnh `ANDROID_HOME` nếu SDK nằm ở nơi khác. Build.ps1 dùng khóa debug tên `androiddebugkey`. Nếu máy mới chưa có khóa và chỉ cần bản thử nghiệm độc lập, tạo một lần bằng lệnh dưới đây. Không thay thế khóa đang dùng để cập nhật thiết bị.

```powershell
$key = "$env:USERPROFILE\.android\debug.keystore"
if (!(Test-Path $key)) {
    New-Item -ItemType Directory -Force "$env:USERPROFILE\.android" | Out-Null
    keytool -genkeypair -keystore $key -storepass android -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
}
```

**Cập nhật tại chỗ cần cùng khóa ký.** Khóa mới tạo không cập nhật đè được bản ký bằng khóa cũ dù tên gói và alias giống nhau. Bản 1.5 dùng khóa debug của máy build. Không dùng khóa debug để phát hành công khai. Không đưa keystore riêng vào mã nguồn hoặc ZIP.

### Build APK

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\theme-companion\Build.ps1
```

1. AAPT đóng gói manifest và tài nguyên vào `raw.apk`.
2. javac biên dịch sáu lớp chính cùng các lớp lồng nhau. D8 tạo `classes.dex` với min API 28.
3. AAPT thêm DEX, zipalign căn chỉnh, apksigner ký và xác minh.
4. AAPT in package, phiên bản, target SDK và activity khởi động.

APK đầu ra là `target/release/Dashboard-VietHoa.apk`. Nếu đổi tên hoặc xóa lớp, dùng cây build sạch vì Build.ps1 lấy toàn bộ tệp .class trong thư mục trung gian. Khi thêm lớp Java mới, bổ sung tệp vào lệnh javac của Build.ps1.

```powershell
$apk = '.\target\release\Dashboard-VietHoa.apk'
java -jar "$env:ANDROID_HOME\build-tools\36.0.0\lib\apksigner.jar" verify --print-certs $apk
Get-FileHash $apk -Algorithm SHA256
```

Thông tin đối chiếu cho **APK 1.5 đã phát hành trên máy build**. Build lại trên máy khác có thể cho tệp khác.

- SHA-256 APK: `D2B8F66FED7D68210824AE49264BD9269DD698414C34A3C7CED83A58BD955072`
- SHA-256 chứng thư ký: `C2892B9524E5D8128A48C899D5EE53FC265D996C717F51F30BDBF0431DD58E4C`

### Đóng gói Windows và cài qua ADB

Trong bản nguồn độc lập, chép ba tệp từ Platform Tools vào vị trí mà Release.ps1 và Monitor.ps1 sử dụng. Trong repo đã có đủ ba tệp thì bỏ qua bước sao chép.

```powershell
New-Item -ItemType Directory -Force .\tools\scrcpy | Out-Null
foreach ($file in 'adb.exe','AdbWinApi.dll','AdbWinUsbApi.dll') {
    Copy-Item "$env:ANDROID_HOME\platform-tools\$file" .\tools\scrcpy\
}
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\theme-companion\Release.ps1
```

Release.ps1 build lại APK, tạo thư mục `target/release/Dashboard-1.5/` và `Dashboard-1.5.zip`. Gói này có APK, ba tệp ADB, README, script và các lệnh CMD. `Package.ps1` là quy trình khác, cần thêm `target/release/android-dashboard.exe`, thư mục `themes` với MTZ, metadata_template.json, theme.toml và LICENSE trong repo đầy đủ.

```powershell
.\tools\scrcpy\adb.exe devices -l
$serial = Read-Host 'Nhap serial hoac IP:port tu danh sach ADB'
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\theme-companion\Monitor.ps1 -Serial $serial -Install
```

Dùng `-Install` để cài và theo dõi. Bỏ `-Install` để chỉ khởi động lại theo dõi. Dùng `-Stop` để dừng hoặc `-Day` để ghi phiên thử 24 giờ. Mỗi lần khởi động theo dõi tạo một phiên thay thế phiên trước. Nếu cùng một điện thoại xuất hiện qua hai kết nối, script so sánh `ro.serialno`. Khi có nhiều điện thoại khác nhau, hãy chọn đích bằng `-Serial`.

<a id="kiem-thu"></a>
## 8. Kiểm thử

### Kiểm thử trên PC

```powershell
New-Item -ItemType Directory -Force .\target\rules-test | Out-Null
javac -encoding UTF-8 --release 11 -d .\target\rules-test .\theme-companion\Rules.java .\theme-companion\RulesTest.java
java -ea -cp .\target\rules-test vn.dashboard.theme.RulesTest
bash ./theme-companion/test-watch.sh
```

Giữ `-ea` để bật Java assertions. Kết quả mong đợi là `Rules passed` và `5 monitor states passed`. Test shell dùng thư mục tạm, giả lập các lệnh Android và kiểm tra thứ tự 0 → 2 → 1 → 4 → 3 cùng độ trễ xác nhận. Dùng Bash có sed, sha1sum, diff và các tiện ích Unix.

RulesTest có chế độ đọc tệp lịch sử qua đối số thứ nhất. Chế độ này có số đếm cố định cho mẫu đêm 23–24/12/2026, không phải công cụ đánh giá mọi nhật ký. Dữ liệu thật không đi kèm gói nguồn. Kiểm thử này không thao tác Chủ đề trên điện thoại.

### Kiểm tra thiết bị sau khi cài

```powershell
$adb = '.\tools\scrcpy\adb.exe'
& $adb -s $serial shell "dumpsys package vn.dashboard.theme | grep versionName"
& $adb -s $serial shell "dumpsys activity services vn.dashboard.theme | grep -E 'Retention|isForeground|Guard'"
& $adb -s $serial shell "dumpsys alarm | grep vn.dashboard.theme | head -5"
& $adb -s $serial shell "settings get system system_locales"
& $adb -s $serial shell "tail -10 /data/local/tmp/vn.dashboard.theme/events.txt"
& $adb -s $serial shell "sha1sum /data/system/theme/com.android.settings"
```

Kiểm tra thủ công ở ba thời điểm: sau khi bật, sau khi khóa và mở màn hình, sau khi khởi động lại. Đối chiếu nhãn trong Cài đặt với nguồn đo, mốc thời gian và Nhật ký bảo vệ. Không cần xóa tệp hệ thống để thử.

<a id="chan-doan"></a>
## 9. Chẩn đoán và bảo trì

| Triệu chứng | Kiểm tra và cách xử lý |
|---|---|
| Có tệp nhưng Cài đặt vẫn tiếng Anh | Kiểm tra `vi-VN` đứng đầu, kiểm tra theme đã áp và nhãn thật. Chỉ lấy mẫu lại sau khi xác nhận đúng bản dịch. |
| Mở APK mới thấy thay đổi | Đọc nhật ký dịch vụ và mốc đo. Việc mở APK đồng bộ dịch vụ, không tự chứng minh ứng dụng đã khôi phục theme. |
| Nguồn ADB quá cũ | Kiểm tra kết nối, chạy lại Theo-doi.cmd. Chế độ ngủ có thể trì hoãn phép đo. |
| Trợ năng chưa kết nối | Mở Quyền Trợ năng, chọn Giữ Cài đặt tiếng Việt. Nếu không bật, ứng dụng vẫn có thể theo dõi nhưng không nhấn Áp dụng. |
| Đã mở Chủ đề nhưng không nhấn | Kiểm tra đúng MTZVN, nút khả dụng, xác nhận bổ sung và tên activity. Mở thủ công nếu giao diện ROM thay đổi. |
| Dịch vụ nền không chạy | Kiểm tra cả hai công tắc và quyền thông báo. Mở Dashboard, xem Nhật ký bảo vệ và kiểm tra các hạn chế chạy nền của HyperOS. |
| Cài đè lỗi chữ ký | So sánh chứng thư. Dùng đúng khóa cũ. Không tự gỡ ứng dụng vì có thể mất dữ liệu. |
| Build báo thiếu SDK hoặc ADB | Kiểm tra ANDROID_HOME, Platform 36, Build Tools 36.0.0 và ba tệp ADB dưới tools/scrcpy. |

### Khi phát triển phiên bản tiếp theo

- Thay giao diện ở `Dashboard.java`. Các chuỗi tiếng Việt hiện chủ yếu nằm trực tiếp trong Java.
- Thay quy tắc ở `Rules.java`, cập nhật `RulesTest.java`. Nếu thay tên theme, rà soát cả `Guard.ID`, URI, nhãn, bộ lọc sự kiện và cách chọn metadata trong `watch.sh`.
- Khi thay mã trạng thái, đồng bộ `watch.sh`, `Monitor.ps1`, `Main.labels`, `Dashboard.refresh()`, `Probe`, `Rules` và các kiểm thử. Trong kho đầy đủ, kiểm tra luôn phía Rust.
- Khi phát hành, tăng versionCode và versionName trong manifest, đổi tiêu đề trợ giúp, tên thư mục trong Release.ps1 và thông tin phiên bản trong README. Kiểm tra cài mới, cài đè, quyền bị từ chối, dữ liệu cũ, màn hình khóa và reboot.


<a id="trang-thai-bao-tri"></a>
## 10. Trạng thái bảo trì 25/12/2026: đã làm / chưa làm

Mục này là sổ ghi để clone về nghiên cứu tiếp. Phân biệt rõ **đã chứng minh trên máy thật** với **đã code/build nhưng chưa có verdict**. Không ghi "đã fix" cho mục chưa qua máy thật.

### Cơ chế đã xác định

- **Cách nạp theme quyết định xác thực.** MTZVN 2027 nạp bằng **Nhập** trong Chủ đề bị ghi là theme bên thứ ba (`isThirdParties=true`): bấm Áp dụng, Chủ đề gọi server Xiaomi xác thực và báo "Không thể kết nối mạng" trên cả 5G lẫn Wi-Fi. Nạp cùng file bằng **Dashboard PC** ghi `isThirdParties=false` nên Áp dụng qua, không xác thực mạng. Đổi title/version/description không cứu được đường Nhập. Quy trình đúng: xuất `MTZVN2027.mtz` → nạp bằng Dashboard PC → Áp dụng. File `.mtz` mở từ Downloads trên máy test bị MicUp chiếm mặc định, Open-with chỉ có MicUp, nên không dùng đường mở file.
- **ID theme** suy từ nội dung file: `nameUUIDFromBytes("mtztool-theme:" + sha1(.mtz))`. Đổi file là đổi ID, phải cập nhật Guard/Rules và đồng bộ ID (Theo-doi.cmd) sau khi nạp bản mới. Guard chỉ bấm Áp dụng khi trang Chủ đề hiện đúng tên bản đã chọn, tránh mở/bấm nhầm bản cũ.
- **Trợ năng bị khoá vì cài sideload.** APK cài ngoài CH Play bị Android/HyperOS khoá Restricted Settings cho AccessibilityService; HyperOS trên máy test ẩn menu "Allow restricted settings" nên bật tay không được. Mở khoá một lần bằng ADB: `adb shell appops set --uid vn.dashboard.theme ACCESS_RESTRICTED_SETTINGS allow`. Sau khi mở khoá, tắt/bật lại Trợ năng bằng tay được (đã chứng minh tối 24/12). Pro Max giữ theme lâu mà không cần bước này vì nó **không dùng AccessibilityService**, nó dùng Shizuku (ghép Wireless debugging trên điện thoại) để có quyền shell.
- **ROM nội địa reset theme sau một thời gian.** Quan sát máy thật: 24/12 khớp 3 tệp lúc 19:04, log ghi thiếu tệp 19:34; qua đêm sáng 25/12 07:02 thiếu tệp. Đây là cửa sổ quan sát, **chưa** phải chu kỳ reset chính xác. Nhật ký realtime ghi mốc thiếu/khớp để đo chu kỳ ở các đêm sau.

### Đã làm và đã chứng minh

- Giao diện chọn theme MTZVN / MTZVN 2027, xuất file thẳng vào Downloads (không qua Share sheet), mở Chủ đề đúng bản đã chọn, hiện rõ đang dùng bản nào, xác minh khớp 3 tệp Cài đặt + SystemUI + Thư viện.
- Theme MTZVN 2027.6 (description giữ nguyên byte bản MTZVN cũ, patch tối thiểu Gallery/date, preview không tên tác giả) áp thành công qua Dashboard PC ngày 24/12; log khớp 3 tệp, đã đồng bộ ID.
- OTA qua AWS VPS Tailscale `http://100.93.33.84:8097/version.json`: app kiểm tra bản mới, tải về kiểm SHA-256 + package + versionCode cao hơn + chữ ký trùng bản đã cài, không tự cài. Lỗi "Files still open" khi tự cài đã sửa (fsync + đóng stream trước `PackageInstaller.Session.commit()`); từ 2.8 OTA tự cài được. Cài tay không cần Tailscale; kiểm tra OTA cần Tailscale vì cổng công khai bị AWS Security Group chặn.
- Nhật ký realtime: làm mới mỗi giây, giữ 200 sự kiện, ghi tới giây mốc ROM reset/thiếu tệp/phục hồi và sự kiện mất Trợ năng (kiểm tra trạng thái hệ thống mỗi phút, phân biệt "đã tắt/khoá" với "bật nhưng chưa kết nối", cảnh báo đỏ + thông báo).
- Phục hồi nền P0: pending recovery giữ qua đêm/reboot nhưng chỉ áp sau đo mới; tách lỗi mở Chủ đề / bấm Áp dụng / tệp không trở lại, mỗi loại tối đa 3 lần rồi nghỉ; `onTaskRemoved`/`onDestroy` hẹn khởi động lại dịch vụ 2/4/7 giây khi hai công tắc còn bật.
- 3.2: bỏ điều kiện ngôn ngữ hệ thống tiếng Việt (máy chạy locale English, theme Việt hoá trên locale Anh — đây là nguyên nhân tự phục hồi bị chặn im lặng tối 24/12), log ghi rõ lý do chưa áp, alarm kiểm tra 5 phút exact, xác nhận thiếu 15 giây, mở khoá/sáng màn hình đo lại ngay.
- Sáng 25/12 log chứng minh chuỗi phát hiện hoạt động: máy khoá thì chờ, mở khoá xác nhận thiếu tệp và tự áp ngay; điểm hụt là không tìm thấy nút Áp dụng (bản 3.3).

### Đã code/build, chưa chứng minh trên máy thật

- **3.4 nhận diện nút Áp dụng**: nhận "Áp dụng mục đã chọn"/Apply selected/立即应用… (loại "đã áp dụng/applied"), đọc cả text + contentDescription, leo tổ tiên nhấn được 8 cấp, nhiều nút trùng chọn nút to/thấp nhất, quét lặp 1,2 giây trong 25 giây, trần 2000 node, tự đóng hộp thoại "Tôi biết", cuộn tìm nút, chạm toạ độ nút đáy trang (thêm quyền gesture — sau cập nhật Trợ năng có thể cần bật lại một lần). Chưa có log tự áp thành công qua đêm.
- **3.3 mở khoá Trợ năng qua Shizuku không cần PC**: dòng "Mở khoá Trợ năng không cần PC" chạy lệnh appops qua Shizuku. Chưa test thật: tối 24/12 người dùng bật tay được vì khoá đã mở từ sáng, Shizuku chưa cài/chưa chạy. Thư viện Shizuku 12.2 chưa kiểm chứng với Shizuku manager hiện tại; khởi động lại máy phải Start Shizuku lại.
- **Gallery Việt hoá**: đã bổ sung chuỗi Ảnh/Album/Hôm nay/Hôm qua + menu vào theme, nhưng chưa có ảnh chụp xác nhận hết tiếng Anh sau 2027.6. Địa danh kiểu `越南，胡志明市` là chuỗi động từ dịch vụ bản đồ theo locale/region, theme không dịch được.

### Chưa làm / hướng nghiên cứu tiếp

1. **Chứng minh giữ qua đêm**: cập nhật 3.4, bật lại Trợ năng nếu cần, để qua đêm, đọc Nhật ký realtime: cần dòng tự áp thành công + khớp 3 tệp sau reset. Nếu hụt, log 3.4 ghi chẩn đoán (tiêu đề khớp chưa, nhãn mẫu trên trang) để sửa đúng điểm.
2. **Đo chu kỳ reset ROM**: xuất/lưu log nhiều đêm, đối chiếu mốc thiếu tệp với sạc, tắt màn hình, mạng, cập nhật Chủ đề. Chưa kết luận reset theo giờ cố định hay theo điều kiện.
3. **Giữ theme trực tiếp bằng Shizuku như Pro Max** (ghi tệp Việt hoá/bật Trợ năng/áp theme bằng quyền shell, không phụ thuộc bấm nút Chủ đề): mới có bước mở khoá, chưa triển khai giữ theme. Đây là hướng tối ưu chính nếu 3.4 vẫn hụt nút.
4. **Test Shizuku thật**: cài Shizuku, ghép Wireless debugging, bấm mở khoá khi Trợ năng đang bị khoá thật, ghi kết quả; kiểm tra tương thích thư viện 12.2.
5. **Gallery**: chụp Thư viện sau 2027.6; nếu vẫn Photos/Today, dump resource Gallery thật từ máy qua ADB để khoá đúng tên chuỗi thay vì đoán ứng viên.
6. **OTA công khai**: hiện Tailscale-only, HTTP cleartext tạm. Cần domain HTTPS nếu muốn cập nhật không cần Tailscale. GitHub Release chưa dùng vì connector chỉ đẩy text, không đẩy binary `.mtz`/APK; `themes/build_mtzvn2027.py` dựng lại `.mtz` từ `MTZOS4.mtz` có sẵn trên repo.
7. **Ký phát hành**: APK vẫn debug-signed; đổi khóa ký sẽ vỡ cài đè, cần chốt keystore chính thức và lưu an toàn trước khi phát hành rộng.
8. **File nhị phân trong git**: `theme-companion/assets/MTZVN2027.mtz` và `theme-companion/libs/shizuku-*.jar` là binary; push bằng git thật mới mang theo được, snapshot connector text-only sẽ thiếu chúng; clone thiếu jar thì lấy Shizuku API/provider 12.2 đặt vào `theme-companion/libs/` đúng hai tên trên, thiếu `.mtz` thì chạy `themes/build_mtzvn2027.py`. `themes/MTZVN2027.mtz` là bản sao trùng SHA-256 với assets, hiện chưa track — quyết định track hay ignore để tránh hai nguồn lệch nhau.
