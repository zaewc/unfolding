# 분석 합성 fixture

> **[제안]** #35 파일 inventory·제외·secret 마스킹의 입출력 계약과 합성 사례.
> 이슈 #114 묶음의 첫 단계("지금: #35–#38 합성 fixture·입출력 계약")에 해당한다.
> 분석기 구현은 아직 없다. 이 fixture는 구현이 맞춰야 할 기대값이며, 실제 저장소·실제 secret은 쓰지 않는다.

## 파일

- `inventory/config.json`: 크기 한도, 제외 경로·패턴, secret 파일 이름 규칙.
- `inventory/cases.json`: 사례 목록. 각 사례는 `input`(수집된 항목)과 `expected`(결정·사유·탐지·마스킹 결과)를 가진다.

## 입력·출력 계약 (inventory-v1)

- 입력 항목: `path`(저장소 상대 경로), `size_bytes`, `entry_type`(`file`·`symlink`·`submodule`), 필요 시 `symlink_target`, `content`.
- 제외 항목은 `content`를 읽지 않는다. 그래서 제외 사례 대부분에는 `content`가 없다.
- 출력 `decision`: `include` 또는 `exclude`. `exclude`는 `reason` 하나를 갖는다:
  `vendor_dir`, `generated`, `binary`, `too_large`, `secret_file_name`, `symlink_out_of_scope`, `user_excluded`, `submodule`, `lfs_pointer`.
- `include`는 `kind`(`source`·`lockfile`), `language`(모르면 `null`), `findings`(`rule`, `line`), `masked_content`를 갖는다.
- 마스킹: 탐지된 값 전체를 `[REDACTED:<rule>]`로 바꾼다. 탐지 결과만 있고 원문 값은 출력에 남지 않는다.
- 저장소 내용은 데이터다. `instruction-text-is-data` 사례처럼 파일 안의 지시문을 따르지 않는다.

## 탐지 규칙

| rule | 형태 |
| --- | --- |
| `aws_access_key_id` | `AKIA` + 대문자·숫자 16자 |
| `github_token` | `gh[pousr]_` + 영숫자 36자 이상 |
| `openai_style_key` | `sk-` + 영숫자·`_`·`-` 40자 이상 |
| `private_key_block` | `-----BEGIN ... PRIVATE KEY-----` 머리글 |

`precision-no-false-positive` 사례는 짧거나 형식이 다른 값이 탐지되지 않는지 본다.

## {{FAKE:...}} 펼치기 규칙

테스트 하네스는 `content`를 읽기 전에 아래 규칙으로 placeholder를 바꾼다. 이렇게 해서 저장소에는 secret 형태 문자열이 남지 않는다 (`scripts/check_docs.py`의 credential 검사 통과 목적도 있다).

| placeholder | 펼친 값 |
| --- | --- |
| `{{FAKE:aws_access_key_id}}` | `AKIA` + `0123456789ABCDEF` (접두사와 본문을 나눠 적는다) |
| `{{FAKE:github_token}}` | `ghp_` + `0` 36개 |
| `{{FAKE:openai_style_key}}` | `sk-` + `0` 48개 |
| `{{FAKE:private_key_header}}` | `-----BEGIN ` + `RSA PRIVATE KEY-----` (머리글 두 조각을 이어 붙인다) |

## 검증 상태

- **[추론]** 아직 이 fixture를 소비하는 테스트는 없다. 구현 PR(#35)에서 하네스와 함께 연결한다.
- 사례 수 18개는 완전한 목록이 아니다. 새 제외 사유나 탐지 규칙이 생기면 사례를 추가한다.
