---
title: Bật tắt chế độ tự đánh thức quan sát ngay trong trang Cài đặt
audience: internal
size: S
ask: test
---

**Là gì:** Chế độ tự đánh thức lượt quan sát khi dự án có sự kiện trước đây chỉ bật được bằng cách sửa cấu hình bằng tay. Từ 31/8, trang Cài đặt có hai ô đánh dấu: một ô bật chế độ, một ô "chạy thử" chỉ ghi lại việc sẽ làm mà không gọi agent.

**Vì sao:** Anh muốn thử tính năng tự quan sát mà không phải nhờ agent sửa cấu hình.

**Nguồn gốc:** Phần nối tiếp của tính năng tự đánh thức quan sát, làm và gộp ngày 31/8, chưa nghiệm thu.

**Chi phí và rủi ro:** Nhỏ, đã xong. Hai ô mặc định tắt. Ô chạy thử chỉ có tác dụng khi ô chính cũng bật. Bật ô chính mà tắt chạy thử thì hệ thống tự giao việc cho agent và tốn lượt gọi mô hình.

**Anh cần làm:** (a) Mở Cài đặt, bật cả hai ô rồi lưu (b) Đóng mà không thử. **Đề xuất:** (a) — bật cả hai là cách an toàn, không tốn chi phí.

**Chuẩn xong:**
- Trang Cài đặt có hai ô, lưu xong mở lại vẫn giữ trạng thái
- Bật cả hai không phát sinh lượt gọi agent nào
