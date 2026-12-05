---
title: wd rời OpenClaw, chạy lại trên Pi Durable với chat Telegram riêng
audience: internal
size: L
ask: build
---

**Là gì:** Viết lại wd từ đầu trong repo waggledance, chạy trên Pi Durable với GPT-6 Astra. wd nhận việc từ bạn qua bot wd trên Telegram, từ main và từ board, rồi giao cho leader từng project. Main và các agent khác vẫn ở OpenClaw.

**Vì sao:** wd thành agent chạy liên tục, tự khôi phục sau restart và chờ được phê duyệt. Chống giao trùng và retry vẫn do daemon Rust giữ.

**Nguồn gốc:** Yêu cầu ngày 2026-12-05, kèm bản kiểm kê từ agent-works.

**Chi phí và rủi ro:** GPT-6 Astra niêm yết khoảng 10 USD mỗi triệu token vào và 50 USD mỗi triệu token ra. Pi Durable còn thử nghiệm, phải ghim phiên bản. Chuyển thẳng không đường lui: wd mới hỏng thì wd ngừng đến khi sửa. wd khởi đầu trống.

**Anh cần làm:** (a) Đồng ý để lên kế hoạch (b) Đổi một quyết định (c) Dừng. **Đề xuất:** (a).

**Chuẩn xong:**
- Bạn nhắn bot wd trên Telegram, wd giao task cho leader và báo lại kết quả
- Main và board của agent-works giao việc được cho wd mới
- Restart wd giữa chừng không giao lại task, không gửi trùng tin, không mất yêu cầu đang chờ
- wd không còn trên OpenClaw, main vẫn chạy bình thường
