//! 분석 job의 운영 `Locator` (#607). 저장소 좌표와 token을 찾는 일은
//! [`RepositoryLocator`]가 하고, 여기서는 실패를 job의 안정 코드로 바꾼다.
//! 코드에는 저장소 이름·token을 넣지 않는다.

use unfolding_adapters::repository_location::{LocateError, RepositoryLocator};
use unfolding_domain::installation_token::InstallationTokenProvider;
use unfolding_domain::source::{CommitRef, InstallationToken};
use uuid::Uuid;

use crate::analysis_initial::Locator;
use crate::analysis_stages::fail;
use crate::worker::JobError;

impl<P: InstallationTokenProvider + Send + Sync> Locator for RepositoryLocator<P> {
    async fn locate(
        &self,
        project_id: Uuid,
        sha: &str,
    ) -> Result<(CommitRef, InstallationToken), JobError> {
        RepositoryLocator::locate(self, project_id, sha)
            .await
            .map_err(|e| match e {
                LocateError::Denied => fail("source_access_denied", false),
                LocateError::RateLimited => fail("source_rate_limited", true),
                LocateError::Unavailable => fail("source_provider_unavailable", true),
                LocateError::Store => fail("source_lookup_unavailable", true),
            })
    }
}
