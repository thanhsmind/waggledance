---
title: Màn hình terminal cập nhật ngay khi anh gửi phím hoặc tin
audience: internal
size: S
ask: test
---

**Là gì:** Trước đây gửi một phím hay một tin vào ô terminal, anh phải chờ đến lần làm mới định kỳ kế tiếp mới thấy kết quả, trung bình gần một giây, qua đường hầm còn lâu hơn. Từ 31/8, gửi thành công là ô đó tự làm mới ngay, rồi thêm hai lần ngắn sau đó để bắt kịp phần agent vẽ ra.

**Vì sao:** Anh gõ trên điện thoại mà màn hình đứng im, tưởng phím không ăn và bấm lại, gây gửi trùng.

**Nguồn gốc:** Anh báo màn hình chậm ngày 31/8; agent đo được máy chủ phản hồi trong vài chục mili giây, độ trễ nằm ở việc chờ làm mới; sửa và gộp cùng ngày.

**Chi phí và rủi ro:** Nhỏ, đã xong. Nhịp làm mới chung không đổi, nên ô không ai gửi gì không tốn thêm băng thông.

**Anh cần làm:** (a) Mở một ô terminal, nhất là trên điện thoại, gửi một phím và xem (b) Đóng mà không thử. **Đề xuất:** (a) — độ trễ là cảm giác, chỉ anh đánh giá được.

**Chuẩn xong:**
- Gửi phím xong, màn hình đổi gần như tức thì
- Ô không ai gửi gì vẫn làm mới như cũ
