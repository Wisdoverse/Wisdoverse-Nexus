use nexis_gateway::connection::ShardedConnectionManager;
use nexis_gateway::metrics;

fn assert_pool_metrics(active: usize, peak: usize, total: usize) {
    let exported = metrics::export();
    for (name, value) in [
        ("nexis_pool_connections_active", active),
        ("nexis_pool_connections_peak", peak),
        ("nexis_pool_connections_total", total),
    ] {
        let expected = format!("{name} {value}");
        let actual = exported
            .lines()
            .find(|line| line.split_ascii_whitespace().next() == Some(name));
        assert_eq!(actual, Some(expected.as_str()));
    }
}

#[tokio::test]
async fn pool_metrics_follow_entries_across_managers() {
    let mut total = 0;
    let mut peak = 0;
    for capacity in 1..=4 {
        let [first, second] =
            std::array::from_fn(|_| ShardedConnectionManager::with_config(capacity, 4));
        let mut first_ids = Vec::new();
        let mut second_ids = Vec::new();
        for count in 0..capacity {
            first_ids.push(first.add_connection("first".to_string()).await);
            total += 1;
            peak = peak.max(2 * count + 1);
            assert_pool_metrics(2 * count + 1, peak, total);

            second_ids.push(second.add_connection("second".to_string()).await);
            total += 1;
            peak = peak.max(2 * count + 2);
            assert_pool_metrics(2 * count + 2, peak, total);
        }
        assert!(first
            .try_add_connection("overflow".to_string())
            .await
            .is_none());
        assert_pool_metrics(2 * capacity, peak, total);

        while let Some(id) = first_ids.pop() {
            first.remove_connection(id).await;
            assert_pool_metrics(first_ids.len() + second_ids.len(), peak, total);
            first.remove_connection(id).await;
            assert_pool_metrics(first_ids.len() + second_ids.len(), peak, total);
        }

        first.add_connection("replacement".to_string()).await;
        total += 1;
        assert_pool_metrics(capacity + 1, peak, total);
        drop(second);
        assert_pool_metrics(1, peak, total);
        drop(first);
        assert_pool_metrics(0, peak, total);
    }
}
