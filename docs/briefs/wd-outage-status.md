---
title: wd báo khi model không trả lời được và có lệnh xem trạng thái
audience: internal
size: M
ask: build
---

**Là gì:** Khi model của wd không trả lời được (hết hạn mức gói ChatGPT, model bị từ chối, mất đăng nhập, nhà cung cấp lỗi), wd nhắn anh một câu trên Telegram nói lý do và giờ dự kiến chạy lại, rồi một câu khi chạy lại được. Khi hết hạn mức có giờ hồi, wd giữ việc chờ tới giờ đó thay vì làm hỏng báo cáo của leader. Thêm lệnh xem trạng thái wd, không lộ bí mật nào. Model mặc định đổi sang bản sol mà gói ChatGPT của anh chấp nhận.

**Vì sao:** Hôm cutover, model bị từ chối mà anh không biết gì, và ba báo cáo của leader bị bỏ hẳn.

**Nguồn gốc:** Anh chọn hai mục này từ bảng so sánh với Pots ngày 5 tháng 12.

**Chi phí và rủi ro:** Vừa. Rủi ro chính là đoán sai lý do lỗi; lỗi lạ được báo là lỗi khác chứ không đoán.

**Anh cần làm:** (a) Làm (b) Hoãn. Đề xuất (a), anh đã chọn.

**Chuẩn xong:**
- Một lần sự cố chỉ có một tin báo và một tin báo đã chạy lại
- Hết hạn mức thì việc chờ rồi tự chạy, không báo cáo nào bị bỏ
- Lệnh trạng thái không in token hay khóa nào
