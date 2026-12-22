# Dọn ảnh và video Zalo theo ngày

Mở **Advanced Tools → Dọn dữ liệu Zalo theo ngày** sau khi chọn điện thoại.

1. Bấm **Quét & phân tích** để quét một lần toàn bộ `/sdcard/Android/data/com.zing.zalo`.
2. Xem bảng tổng quan **Ảnh / Video / Dung lượng** theo các mốc tuổi (**≤ 30 ngày**, **31–60 ngày**, **61–90 ngày**, **91–180 ngày**, **> 180 ngày**) cùng dung lượng dữ liệu **Khác** (tài liệu `file_resource`, DB...) được giữ an toàn.
3. Mở **Top nhóm / thư mục chiếm nhiều dung lượng** để xem nhóm nào ngốn bộ nhớ nhất, và bấm **Lọc** nếu muốn dọn riêng một nhóm/thư mục.
4. Chọn mốc thời gian giữ lại (**30 ngày**, **60 ngày**, **90 ngày**, **6 tháng**, hoặc nhập `YYYY-MM-DD`), chọn **Ảnh**, **Video**, hoặc cả hai — danh sách xem trước cập nhật **tức thì** mà không phải quét lại máy.
5. Kiểm tra điện thoại, mốc ngày, bộ lọc, số lượng và dung lượng; đánh dấu xác nhận rồi bấm **Xóa tệp đã xem trước**.

## Tối ưu tốc độ & an toàn

- **Quét một lần, lọc tại chỗ:** Thay đổi mốc ngày (30/60/90/180 ngày), bật/tắt Ảnh hoặc Video, hoặc lọc riêng từng nhóm không cần quét lại điện thoại.
- **Xóa theo lô 500 tệp/lệnh qua stdin:** Giảm ~25 lần số vòng gọi `adb shell` so với phiên bản cũ (20 tệp/lệnh qua tham số CLI), đồng thời tránh giới hạn độ dài dòng lệnh Windows.
- **An toàn trước khi xóa:** Kiểm tra lại đường dẫn gốc `readlink -f`, kiểm tra thư mục cha không phải liên kết tượng trưng, kiểm tra từng tệp thường (`[ ! -L ] && [ -f ]`) khớp cả ngày sửa đổi lẫn kích thước (`stat -c '%Y|%s'`), rồi mới `rm --`. Tệp thay đổi/không còn/liên kết tượng trưng sẽ bị bỏ qua.
- **Có tiến độ & dừng an toàn:** Hiển thị tiến độ từng lô (số tệp, dung lượng ước tính đã giải phóng) và nút **Dừng sau đợt hiện tại**. Dừng không khôi phục tệp đã xóa; hãy quét lại trước khi tiếp tục.
- **Phạm vi:** Chỉ xử lý tệp thường có đuôi ảnh (`jxl`, `jpg`, `jpeg`, `png`, `webp`, `heic`, `heif`, `gif`, `avif`, `bmp`) và video (`mp4`, `mkv`, `mov`, `3gp`, `webm`, `avi`, `m4v`) trong `/sdcard/Android/data/com.zing.zalo`. Không xóa DB tin nhắn, không chạy `pm clear`, không xóa thư mục hoặc tài liệu trong `file_resource`.

Ngày được tính theo thời gian sửa đổi tệp (UTC+7), không phải ngày gửi tin nhắn hoặc ngày chụp EXIF. Tệp đúng ngày mốc được giữ. Ảnh/video đã xóa không có thùng rác và có thể không tải lại được từ tin nhắn. Báo cáo được lưu cục bộ tại `android-dashboard/reports`.
