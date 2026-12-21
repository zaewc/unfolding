# 분석 합성 fixture

> **[제안]** #35 파일 inventory·제외·secret 마스킹의 입출력 계약과 합성 사례.
> 이슈 #114 묶음의 첫 단계("지금: #35–#38 합성 fixture·입출력 계약")에 해당한다.
> 분석기 구현은 아직 없다. 이 fixture는 구현이 맞춰야 할 기대값이며, 실제 저장소·실제 secret은 쓰지 않는다.

## 파일

- `inventory/config.json`: 크기 한도, 제외 경로·패턴, secret 파일 이름 규칙.
- `inventory/cases.json`: 사례 목록. 각 사례는 `input`(수집된 항목)과 `expected`(결정·사유·탐지·마스킹 결과)를 가진다.

## 입력·출력 계약 (inventory-v2)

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
| `email_address` | `local@domain.tld`(마지막 조각은 영문자 2자 이상). `git@host`는 제외 |
| `phone_number` | `0N(N)-NNN(N)-NNNN`, 구분자 없는 `01[016789]` + 7~8자리, `+` 뒤 숫자 9~15자리(공백·`-` 허용). 앞뒤가 숫자·`-`·영문자면 제외 |
| `resident_registration_number` | `YYMMDD-GNNNNNN`(G 1~8, 월 01~12, 일 01~31) |

**[확인]** 2026-12-21 #586: 위 표의 마지막 세 규칙은 개인정보 규칙이다(inventory-v2). 사람 이름, 주소, 저장소 URL은 형식으로 잡기 어려워 탐지하지 않는다. `+1 2026-12-21`처럼 `+` 뒤에 오는 날짜는 전화번호로 잘못 가려질 수 있다. 업로드 문서 마스킹(`profile::masking`)은 같은 개념을 `EMAIL`·`PHONE`·`RRN` 라벨로 쓴다. 두 계약은 따로 버전이 붙어 이름을 맞추지 않았다.

`precision-no-false-positive` 사례는 짧거나 형식이 다른 값이 탐지되지 않는지 본다. `personal-information-no-false-positive` 사례는 `@scope/pkg`, `git@host`, `pkg@1.2.3`, 날짜, UUID, 데코레이터가 개인정보로 잡히지 않는지 본다.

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
- 사례 수 22개는 완전한 목록이 아니다. 새 제외 사유나 탐지 규칙이 생기면 사례를 추가한다.
