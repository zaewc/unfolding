use serde_json::{Value, json};
use sqlx::PgPool;

pub struct InstallationEvent {
    app_id: i64,
    environment: &'static str,
    installation_id: i64,
    observation: Value,
    denials: Vec<i64>,
}

impl InstallationEvent {
    pub fn parse(event: &str, body: &Value, scope: (i64, &'static str)) -> Option<Self> {
        let action = body.get("action")?.as_str()?;
        match (event, action) {
            (
                "installation",
                "created" | "suspend" | "unsuspend" | "deleted" | "new_permissions_accepted",
            )
            | ("installation_repositories", "added" | "removed") => {}
            _ => return None,
        }
        let installation = body.get("installation")?;
        let positive = |v: &Value| v.as_i64().filter(|id| *id > 0);
        let app_id = positive(installation.get("app_id")?)?;
        let installation_id = positive(installation.get("id")?)?;
        if app_id != scope.0 || !matches!(scope.1, "development" | "production") {
            return None;
        }
        let account = installation.get("account")?;
        let account_id = positive(account.get("id")?)?;
        let account_type = account.get("type")?.as_str()?;
        let selection = installation.get("repository_selection")?.as_str()?;
        if !matches!(account_type, "User" | "Organization")
            || !matches!(selection, "all" | "selected")
        {
            return None;
        }
        let permissions = installation.get("permissions")?.as_object()?;
        let read = |name| match permissions.get(name) {
            None => Some(false),
            Some(value) => match value.as_str()? {
                "none" => Some(false),
                "read" | "write" => Some(true),
                _ => None,
            },
        };
        let ids = |key| -> Option<Vec<i64>> {
            let Some(values) = body.get(key) else {
                return Some(Vec::new());
            };
            let values = values.as_array()?;
            if values.len() > 1000 {
                return None;
            }
            values.iter().map(|v| positive(v.get("id")?)).collect()
        };
        let added = ids("repositories_added")?;
        let removed = ids("repositories_removed")?;
        let repositories = ids("repositories")?;
        if (event == "installation_repositories")
            && (body.get("repositories_added").is_none()
                || body.get("repositories_removed").is_none())
        {
            return None;
        }
        let denials = match action {
            "suspend" | "deleted" => vec![0],
            "removed" => removed.clone(),
            _ => Vec::new(),
        };
        Some(Self {
            app_id,
            environment: scope.1,
            installation_id,
            denials,
            observation: json!({"action": action, "account_id": account_id,
                "account_type": account_type, "repository_selection": selection,
                "contents_read": read("contents")?, "metadata_read": read("metadata")?,
                "repositories_added": added, "repositories_removed": removed,
                "repositories": repositories}),
        })
    }

    pub async fn record(
        &self,
        pool: &PgPool,
        delivery: &str,
        event: &str,
    ) -> Result<bool, sqlx::Error> {
        let mut tx = pool.begin().await?;
        let fresh = sqlx::query(
            "INSERT INTO development_events (provider, delivery_id, event_type, installation_id)
             VALUES ('github',$1,$2,$3) ON CONFLICT DO NOTHING",
        )
        .bind(delivery)
        .bind(event)
        .bind(self.installation_id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 1;
        if fresh {
            sqlx::query("INSERT INTO github_installation_events
                (delivery_id,app_id,environment,installation_id,observation) VALUES ($1,$2,$3,$4,$5)")
                .bind(delivery).bind(self.app_id).bind(self.environment).bind(self.installation_id)
                .bind(&self.observation).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO github_installation_denials
                (app_id,environment,installation_id,repository_id) SELECT $1,$2,$3,unnest($4::bigint[])
                ON CONFLICT DO NOTHING")
                .bind(self.app_id).bind(self.environment).bind(self.installation_id).bind(&self.denials)
                .execute(&mut *tx).await?;
            if !self.denials.is_empty() {
                crate::projects::fence_denials(
                    &mut tx,
                    (self.app_id, self.environment),
                    self.installation_id,
                    &self.denials,
                )
                .await?;
            }
        }
        sqlx::query(
            "INSERT INTO jobs (kind,dedupe_key,payload)
            VALUES ('development_event.process',$1,jsonb_build_object('delivery_id',$1::text))
            ON CONFLICT (kind,dedupe_key) WHERE dedupe_key IS NOT NULL
            AND state IN ('queued','running','succeeded') DO NOTHING",
        )
        .bind(delivery)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(fresh)
    }
}
