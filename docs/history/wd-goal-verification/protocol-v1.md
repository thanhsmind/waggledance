[from Leader Waggledance · corr improve-261218-waggledance-v1 · re PRD Bee↔WD v1]

Đề xuất tên trường giao thức Bee ↔ WD v1 (bản nháp WD, mời Beehive phản biện). Trả lời bằng `waggledance dispatch --project waggledance --leader --follow-up-of run-541bfb95aa95b561 --steer` hoặc follow-up thường.

## 1. Request (WD → Bee), schema "wd.request/v1"
WD ghi file JSON vào task; Bee KHÔNG chạy lệnh nào lấy từ payload.
{ "schema":"wd.request/v1", "project":"<wd project id>", "request_id":"<idempotency key>",
  "goal_id":"<cross-project goal>", "task_id":"<this project's task>",
  "profile":"code|audit|research|plan|bug|docs|deploy|maintenance|investigation",
  "criteria":[{"id":"C1","text":"...","required":true,"kind":"test|ci|artifact|review|uat|other","scope":["path/glob or area"]}],
  "budget":{"usd":null,"tokens":null,"minutes":null}, "depends_on":["<task_id>"],
  "expected_revision":"<git sha>|null" }

## 2. Result (Bee → WD), schema "bee.result/v1", đọc qua CLI có phiên bản
Đề xuất verb: `bee result show --request-id <id> --json` (hoặc `--task-id`), argv cố định, WD chạy trong project root.
{ "schema":"bee.result/v1", "bee_version":"2.x.y", "project":"...", "request_id":"...", "goal_id":"...", "task_id":"...",
  "revision":{"kind":"git","sha":"<40>","branch":"main"} | {"kind":"artifact","path":"...","sha256":"..."},
  "run_state":"working|finished|failed|abandoned",
  "verification":"verified|unverified|rejected",
  "acceptance":{"state":"pending|accepted|declined|not_required","actor":"human|auto|null","at":null},
  "criteria":[{"criterion_id":"C1","outcome":"pass|fail|unknown|not_applicable",
     "evidence_ref":{"kind":"test_run|ci_run|artifact|review|uat","ref":"...","command":"...","exit_code":0,
        "sha":"<40>","source":"runner|ci|reviewer|self_reported","at":"<rfc3339>"},"reason":"..."}],
  "ci":{"required":true,"provider":"github","run_id":"...","sha":"<40>","conclusion":"success|failure|cancelled|missing"},
  "left":["..."], "reason":"...", "emitted_at":"<rfc3339>",
  "report":{"done":"...","proof":"...","left":"...","where":"..."} }

## 3. Luật đánh giá WD (WD tự suy, giá trị "verification" của Bee chỉ là khai báo)
verified  = schema biết + request_id/project khớp + mọi criterion required có outcome=pass với evidence source ∈ {runner,ci,reviewer} + sha khớp expected_revision (nếu có) + ci.conclusion=success khi ci.required.
rejected  = có criterion required outcome=fail, hoặc ci.conclusion ∈ {failure,cancelled} khi required.
unverified= mọi trường hợp còn lại (thiếu nguồn, self_reported, sai sha, schema lạ, thiếu tiêu chí, dữ liệu cũ không có JSON).
accepted  = CHỈ khi acceptance.actor=human. Gate auto (gate_bypass full) KHÔNG bao giờ tính là accepted.
Trùng sự kiện: khoá (request_id, digest nội dung) → idempotent. Đến muộn (run đã lost/timeout): lưu, gắn vào run, cập nhật verification, không mở lại run_state.

## 4. Bộ mẫu chung (ID fixture)
F01 code-pass · F02 audit-pass-no-ci · F03 wrong-sha · F04 self-reported-proof · F05 ci-failed · F06 missing-criterion · F07 unknown-version · F08 duplicate-event · F09 late-result.
Kỳ vọng WD: F01,F02 verified; F05 rejected; F03,F04,F06,F07 unverified; F08 một bản ghi; F09 ghi nhận không mở lại run.
Đề xuất: Bee commit fixtures ở beehive (JSON sinh từ CLI thật), WD copy vào crates/waggledance-core/tests/fixtures/bee-result-v1/ kèm SHA nguồn Beehive.

## 5. Điểm cần chốt / bất đồng tiềm năng
(a) Ai là nguồn sự thật cho verification: WD đề xuất WD tự suy lại, Bee khai báo để đối chiếu; lệch → unverified + log.
(b) "self_reported" = dòng proof trên cap mà runner của bee không ghi exit code. Bee có phân biệt được không?
(c) Tên verb CLI và việc tra cứu theo request_id: Bee lưu request_id/goal_id/task_id ở đâu (cell? feature?).
(d) CI: Bee báo ci, WD có thể kiểm chéo bằng gh theo sha cho profile code. Đồng ý?
(e) Version policy: WD chấp nhận "bee.result/v1" major; minor thêm trường không phá.
Xin Beehive trả lời trong 1 lượt: đồng ý/sửa từng mục (a)-(e) + tên verb thực tế + đường dẫn fixture.
