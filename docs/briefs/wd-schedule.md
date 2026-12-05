---
title: wd tự hẹn giờ, có việc lặp lại và tự đi xem việc của đội
audience: internal
size: M
ask: build
---

**Là gì:** wd tự đặt lời nhắc một lần và việc lặp lại (mỗi 30 phút, hoặc theo cron). Anh và agent khác đặt được bằng lệnh wd wake và wd routine. Mặc định có việc look lúc 8h, 11h, 14h, 17h, 20h: wd xem việc đã giao và bảng việc, chỉ nhắn anh khi cần. Lịch còn nguyên khi wd khởi động lại.

**Vì sao:** Lâu nay wd chỉ làm khi có người gọi. Muốn làm quản lý đội, wd phải tự quay lại kiểm tra và giữ lời hẹn.

**Nguồn gốc:** Anh yêu cầu ngày 6 tháng 12, lấy Pots (pi-durable-bot) làm mẫu. Đây là phần đầu trong ba phần: lịch, rồi bộ nhớ, rồi agent con.

**Chi phí và rủi ro:** Vừa. Rủi ro chính là nhắn anh quá nhiều; wd được phép im lặng khi không có gì đáng báo. Không làm loại lịch chạy lệnh shell.

**Anh cần làm:** (a) Làm (b) Hoãn. Đề xuất (a), anh đã chọn.

**Chuẩn xong:**
- Một lời nhắc đặt xong vẫn chạy đúng giờ sau khi wd khởi động lại, và chỉ chạy một lần
- Việc lặp lại bị lỡ trong lúc wd tắt thì bỏ qua, không chạy dồn
- look không nhắn gì khi không có chuyện cần anh
