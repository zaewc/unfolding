# AI 공급자 삭제 요청 읽기 계약

> **[확인]** 2027-01-02 #587 로그인한 사용자가 자기 AI 공급자 삭제 요청의 처리 상태를 읽는 `GET /me/ai-provider-deletions` 계약이다. 응답 모양은 [#587 설계](https://github.com/zaewc/unfolding/issues/587#issuecomment-8068678317) 7번과 [zaewc 답변](https://github.com/zaewc/unfolding/issues/587#issuecomment-8085768701)(2026-12-26)을 따른다.
> 구현은 `crates/app/src/provider_deletion.rs`, 테스트는 `crates/app/tests/provider_deletion.rs`다. 요청이 생기는 규칙과 운영자 경로는 [Developer Data Privacy](../docs/security/developer-data-privacy.md#ai-공급자-삭제-요청-기록-587)가 정본이다.

## 요청

`GET /me/ai-provider-deletions`. 세션 쿠키로 인증하고 파라미터는 없다. 사용자는 세션에서만 정하므로 다른 사용자의 요청을 지정할 수 없다.

## 응답 (200)

헤더는 `Cache-Control: no-store`다. 최근에 생긴 요청이 먼저 오고, 없으면 `requests`가 빈 배열이다. 페이지는 나누지 않는다.

```json
{
  "requests": [
    {
      "id": "6f1c1f0e-3d5b-4a53-9a50-1f0d5a8f2b11",
      "status": "refused",
      "outcome": "provider_unidentifiable",
      "created_at": "2026-12-26T01:00:00Z",
      "requested_at": "2026-12-27T01:00:00Z",
      "resolved_at": "2026-12-30T01:00:00Z"
    }
  ]
}
```

| `status` | 의미 | `outcome` | `requested_at` | `resolved_at` |
| --- | --- | --- | --- | --- |
| `pending` | 아직 공급자에 요청하지 않았다 | `null` | `null` | `null` |
| `requested` | 공급자에 요청했고 답을 기다린다 | `null` | 시각 | `null` |
| `completed` | 공급자가 삭제했다고 답했다. **서비스가 삭제를 확인한 것은 아니다** | `provider_confirmed` | 시각 | 시각 |
| `refused` | 삭제되지 않았다 | `provider_unidentifiable`(공급자가 데이터를 찾지 못함) 또는 `provider_refused`(공급자가 거부함) | 시각 | 시각 |

- 시각은 UTC RFC 3339이고 초 단위다.
- 공급자 계정·서비스·호출 기간·호출 수·사유는 넣지 않는다. 한 사용자에게 여러 요청이 있을 수 있다.
- 빈 배열은 접수된 요청이 없다는 뜻이며, 공급자에 데이터가 없다는 뜻은 아니다.
- 계정을 삭제하면 요청과 사용자의 연결이 지워지고 세션도 없어져 조회할 수 없다.

## 오류

[공통 오류 응답](README.md#공통-오류-응답)을 따른다.

| HTTP | 경우 |
| --- | --- |
| 401 | 세션이 없거나 만료·폐기됨 |
| 500 | 저장소 오류 |
