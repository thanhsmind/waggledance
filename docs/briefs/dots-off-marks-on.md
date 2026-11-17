---
title: Màn terminal bỏ chấm trạng thái, biểu tượng agent tự báo trạng thái
audience: internal
size: S
ask: test
---

**Là gì:** Trước đây mỗi ô agent trên các màn terminal có một chấm màu báo trạng thái cạnh biểu tượng agent. Nay chấm bị bỏ ở cả năm nơi: màu biểu tượng chính là trạng thái, và nơi không có chữ trạng thái thì biểu tượng tự đọc ra cho trình đọc màn hình.

**Vì sao:** Chấm và biểu tượng nói cùng một điều, làm dòng thông tin chật; bỏ chấm cho gọn.

**Nguồn gốc:** Làm ngày 25/08/2026, ngay sau khi biểu tượng agent được tô màu theo trạng thái.

**Chi phí và rủi ro:** Nhỏ, một bước. Bản ghi báo chưa gộp, nhưng thay đổi thực ra đã nằm trên nhánh chính từ tháng 8. Nguồn mỏng: không có tài liệu bối cảnh, chỉ có bản ghi bước làm và lịch sử thay đổi. Quy tắc đã ghi vào đặc tả giao diện.

**Anh cần làm:** (a) Thử và chấp nhận (b) Báo lỗi. **Đề xuất:** (a) Thử và chấp nhận — anh đã dùng giao diện này hai tháng.

**Chuẩn xong:**
- Mở tab Terminals, không còn chấm trạng thái nào
- Biểu tượng agent đổi màu khi agent chuyển từ bận sang chờ
- Việc này rời khỏi danh sách việc đang mở
