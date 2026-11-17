---
title: Màn Changes cho xem code đã sửa của từng dự án, hai bên đối chiếu
audience: internal
size: L
ask: test
---

**Là gì:** Trước đây anh không xem được agent đã sửa gì nếu không mở máy. Giờ mỗi dự án có màn Changes: danh sách file đổi bên trái, từng file hiện cũ và mới cạnh nhau, có ô đánh dấu đã xem; chọn được một lần lưu cũ để so; trang terminal của dự án cũng mở được bảng Files | Diff.

**Vì sao:** Duyệt việc agent làm từ điện thoại mà không thấy thay đổi thì chỉ duyệt mù.

**Nguồn gốc:** Anh yêu cầu ngày 30/8 kèm ảnh chụp; bổ sung ô chọn mốc so sánh và bảng cạnh terminal sau khi anh thử, gộp vào bản chính cùng ngày.

**Chi phí và rủi ro:** Lớn, đã xong. File bí mật và thư mục bị chặn không bao giờ hiện. Dự án không phải kho git thì màn hiện lời giải thích.

**Anh cần làm:** (a) Thử rồi đóng (b) Báo lỗi (c) Bỏ. **Đề xuất:** (a) — màn này đã là nền cho hai việc sau nó.

**Chuẩn xong:**
- Mở màn Changes của một dự án, thấy danh sách file và phần sửa
- Chọn một lần lưu cũ thì thấy đúng thay đổi của lần đó
- Đánh dấu đã xem thì bộ đếm tăng, tải lại vẫn giữ
