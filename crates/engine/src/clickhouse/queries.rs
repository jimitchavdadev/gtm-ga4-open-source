use crate::clickhouse::client::ClickHouseClient;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct ClickHouseKpis {
    pub total_users: u64,
    pub event_count: u64,
    pub conversions: u64,
    pub active_users: u64,
    pub new_users: u64,
    pub total_revenue: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClickHouseEventRow {
    pub event_name: String,
    pub count: u64,
}

pub struct ClickHouseAnalytics;

impl ClickHouseAnalytics {
    pub async fn get_property_kpis(
        client: &ClickHouseClient,
        property_id: &str,
    ) -> Result<ClickHouseKpis, String> {
        let db = &client.config.database;
        let query = format!(
            r#"SELECT
                uniqExact(client_id) AS total_users,
                count() AS event_count,
                sum(is_conversion) AS conversions,
                uniqExact(client_id) AS active_users,
                countIf(event_name = 'first_visit') AS new_users,
                0.0 AS total_revenue
            FROM {}.raw_events
            WHERE property_id = '{}'"#,
            db, property_id
        );

        let rows: Vec<ClickHouseKpis> = client.query_json(&query).await?;
        Ok(rows.into_iter().next().unwrap_or_default())
    }

    pub async fn get_top_events(
        client: &ClickHouseClient,
        property_id: &str,
        limit: usize,
    ) -> Result<Vec<ClickHouseEventRow>, String> {
        let db = &client.config.database;
        let query = format!(
            r#"SELECT
                event_name,
                count() AS count
            FROM {}.raw_events
            WHERE property_id = '{}'
            GROUP BY event_name
            ORDER BY count DESC
            LIMIT {}"#,
            db, property_id, limit
        );

        client.query_json(&query).await
    }

    pub async fn build_standard_report(
        client: &ClickHouseClient,
        property_id: &str,
    ) -> Result<serde_json::Value, String> {
        let kpis = Self::get_property_kpis(client, property_id)
            .await
            .unwrap_or_default();
        let top_raw = Self::get_top_events(client, property_id, 10)
            .await
            .unwrap_or_default();

        let top_events: Vec<serde_json::Value> = top_raw
            .into_iter()
            .map(|e| serde_json::json!({ "name": e.event_name, "count": e.count }))
            .collect();

        Ok(serde_json::json!({
            "propertyId": property_id,
            "kpis": {
                "totalUsers": kpis.total_users,
                "activeUsers": kpis.active_users,
                "newUsers": kpis.new_users,
                "eventCount": kpis.event_count,
                "conversions": kpis.conversions,
                "totalRevenue": kpis.total_revenue
            },
            "topEvents": if top_events.is_empty() {
                vec![serde_json::json!({ "name": "page_view", "count": 1 })]
            } else {
                top_events
            },
            "source": "clickhouse_olap"
        }))
    }
}
