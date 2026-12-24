# Dashboard 2.6 và Tool Pro Max Mobile 1.4.7

Đối chiếu manifest bằng Craft Anything CLI 0.7.0 trên bản Dashboard vừa ký và APK Pro Max gốc có SHA-256 `FE8C8E13FE2EBD41063FEF1B521A3C48FA446F9CB0ADD356A2388792DA2E3B87`.

```powershell
craft-anything-cli.exe --deep android-components-list --path (Resolve-Path $apk).Path
```

| Quan sát | Dashboard 2.6 | Pro Max 1.4.7 |
|---|---|---|
| Dịch vụ / receiver toàn ứng dụng | 2 / 5 | 17 / 12 |
| Theo dõi theme | Retention, Main$Watch, Main$Recover | ThemeRetentionService, ThemeProtectionAlarmReceiver, ThemeSessionJob |
| Khi khởi động | Main$Boot | MtzGuardBootReceiver |
| Dịch vụ yêu cầu BIND_ACCESSIBILITY_SERVICE | Guard | Không thấy trong manifest |

Dashboard dùng Trợ năng khi người dùng bật tự phục hồi. Retention lên lịch phục hồi khi dịch vụ dừng hoặc tác vụ bị vuốt đi nếu người dùng vẫn bật chức năng này. Kết quả kiểm tra dựa trên ba tệp của phiên bản đã chọn. Tên hiển thị MTZVN 2027 trong Chủ đề được dùng để kiểm tra trang trước khi nhấn, không đủ để phân biệt 2027.3 và 2027.4.

Trên Xiaomi 15 Ultra, phép đo chỉ đọc tìm được metadata 2027.3, chưa tìm được 2027.4. Cả ba tệp đang hoạt động khớp MTZVN thường. Chưa kiểm chứng thao tác áp theme của bản 2.6 trên thiết bị. Manifest không xác định được cách Pro Max nhận diện MTZ, tỉ lệ phục hồi hay mức tiêu thụ pin. Cần chạy đối chứng riêng trên cùng ROM và cùng thời gian khóa màn hình để kết luận.
