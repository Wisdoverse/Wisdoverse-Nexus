//! Qdrant vector store implementation

use async_trait::async_trait;
use nexis_protocol::timestamp::{format_rfc3339, parse_rfc3339, UtcTimestamp};
use qdrant_client::qdrant::{
    point_id::PointIdOptions, vector_output::Vector as OutputVector,
    vectors_output::VectorsOptions, Condition, CreateCollectionBuilder, DeletePointsBuilder,
    Distance, GetPointsBuilder, PointId, PointStruct, QueryPointsBuilder, RetrievedPoint,
    UpsertPointsBuilder, VectorParamsBuilder,
};
use qdrant_client::{Payload, Qdrant};
use std::collections::HashMap;
use std::time::Duration;
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::error::{VectorError, VectorResult};
use crate::store::VectorStore;
use crate::types::{BatchResult, Document, DocumentMetadata, SearchQuery, SearchResult, Vector};

/// Configuration for Qdrant connection
#[derive(Debug, Clone)]
pub struct QdrantConfig {
    /// Qdrant server URL
    pub url: String,
    /// Collection name
    pub collection_name: String,
    /// Vector dimension
    pub dimension: usize,
    /// API key (optional)
    pub api_key: Option<String>,
    /// Connection timeout in seconds
    pub timeout_secs: u64,
}

impl Default for QdrantConfig {
    fn default() -> Self {
        Self {
            url: "http://localhost:6334".to_string(),
            collection_name: "nexis_vectors".to_string(),
            dimension: 1536,
            api_key: None,
            timeout_secs: 30,
        }
    }
}

impl QdrantConfig {
    /// Create a new configuration
    pub fn new(
        url: impl Into<String>,
        collection_name: impl Into<String>,
        dimension: usize,
    ) -> Self {
        Self {
            url: url.into(),
            collection_name: collection_name.into(),
            dimension,
            ..Default::default()
        }
    }

    /// Set API key
    pub fn with_api_key(mut self, api_key: impl Into<String>) -> Self {
        self.api_key = Some(api_key.into());
        self
    }

    /// Set connection timeout
    pub fn with_timeout(mut self, timeout_secs: u64) -> Self {
        self.timeout_secs = timeout_secs;
        self
    }
}

/// Qdrant vector store implementation
pub struct QdrantVectorStore {
    client: Qdrant,
    config: QdrantConfig,
}

impl QdrantVectorStore {
    /// Create a new Qdrant vector store
    pub async fn new(config: QdrantConfig) -> VectorResult<Self> {
        let mut builder = Qdrant::from_url(&config.url);

        if let Some(ref api_key) = config.api_key {
            builder = builder.api_key(api_key.clone());
        }

        builder = builder.timeout(Duration::from_secs(config.timeout_secs));

        let client = builder
            .build()
            .map_err(|e| VectorError::connection(e.to_string()))?;

        let store = Self { client, config };
        store.ensure_collection().await?;

        info!(
            collection = %store.config.collection_name,
            dimension = store.config.dimension,
            "Qdrant vector store initialized"
        );

        Ok(store)
    }

    /// Ensure the collection exists
    async fn ensure_collection(&self) -> VectorResult<()> {
        let collection_name = &self.config.collection_name;

        let collections = self
            .client
            .list_collections()
            .await
            .map_err(|e| VectorError::backend("qdrant", e.to_string()))?;

        let exists = collections
            .collections
            .iter()
            .any(|c| c.name == *collection_name);

        if !exists {
            info!(collection = %collection_name, dimension = self.config.dimension, "Creating Qdrant collection");

            self.client
                .create_collection(
                    CreateCollectionBuilder::new(collection_name).vectors_config(
                        VectorParamsBuilder::new(self.config.dimension as u64, Distance::Cosine),
                    ),
                )
                .await
                .map_err(|e| VectorError::backend("qdrant", e.to_string()))?;

            debug!(collection = %collection_name, "Collection created successfully");
        }

        Ok(())
    }

    /// Convert document to Qdrant point
    fn doc_to_point(&self, doc: &Document) -> VectorResult<PointStruct> {
        let id = doc.id.to_string();
        let vector = doc.vector.data.clone();

        let mut payload = Payload::new();
        payload.insert("content", doc.content.clone());
        payload.insert("created_at", format_rfc3339(doc.created_at));
        payload.insert("updated_at", format_rfc3339(doc.updated_at));

        if let Some(room_id) = doc.metadata.room_id {
            payload.insert("room_id", room_id.to_string());
        }
        if let Some(user_id) = doc.metadata.user_id {
            payload.insert("user_id", user_id.to_string());
        }
        if let Some(message_id) = doc.metadata.message_id {
            payload.insert("message_id", message_id.to_string());
        }
        payload.insert("tags", doc.metadata.tags.clone());

        Ok(PointStruct::new(id, vector, payload))
    }

    /// Extract UUID string from PointId
    fn extract_uuid(point_id: &Option<PointId>) -> Option<String> {
        point_id.as_ref().and_then(|id| match &id.point_id_options {
            Some(PointIdOptions::Uuid(uuid)) => Some(uuid.clone()),
            Some(PointIdOptions::Num(num)) => Some(num.to_string()),
            None => None,
        })
    }

    /// Get string value from payload
    fn get_string_value(
        payload: &HashMap<String, qdrant_client::qdrant::Value>,
        key: &str,
    ) -> Option<String> {
        payload.get(key).and_then(|v| {
            v.kind.as_ref().and_then(|k| match k {
                qdrant_client::qdrant::value::Kind::StringValue(s) => Some(s.clone()),
                _ => None,
            })
        })
    }

    /// Get list value from payload
    fn get_list_value(
        payload: &HashMap<String, qdrant_client::qdrant::Value>,
        key: &str,
    ) -> Vec<String> {
        payload
            .get(key)
            .and_then(|v| {
                v.kind.as_ref().and_then(|k| match k {
                    qdrant_client::qdrant::value::Kind::ListValue(list) => Some(
                        list.values
                            .iter()
                            .filter_map(|v| {
                                v.kind.as_ref().and_then(|k| match k {
                                    qdrant_client::qdrant::value::Kind::StringValue(s) => {
                                        Some(s.clone())
                                    }
                                    _ => None,
                                })
                            })
                            .collect(),
                    ),
                    _ => None,
                })
            })
            .unwrap_or_default()
    }

    fn read_timestamp(
        payload: &HashMap<String, qdrant_client::qdrant::Value>,
        key: &str,
    ) -> VectorResult<UtcTimestamp> {
        let Some(value) = payload.get(key) else {
            return Ok(UtcTimestamp::now_utc());
        };
        let Some(qdrant_client::qdrant::value::Kind::StringValue(value)) = &value.kind else {
            return Err(VectorError::storage(format!(
                "Qdrant {key} must be a timestamp string"
            )));
        };
        parse_rfc3339(value).map_err(|error| {
            VectorError::storage(format!("Invalid Qdrant {key} timestamp: {error}"))
        })
    }

    /// Extract vector data from VectorsOutput
    #[allow(deprecated)]
    fn extract_vector(vectors: &Option<qdrant_client::qdrant::VectorsOutput>) -> Option<Vec<f32>> {
        let output = match vectors.as_ref()?.vectors_options.as_ref()? {
            VectorsOptions::Vector(vector) => vector,
            VectorsOptions::Vectors(named_vectors) if named_vectors.vectors.len() == 1 => {
                named_vectors.vectors.values().next()?
            }
            VectorsOptions::Vectors(_) => return None,
        };
        let data = match &output.vector {
            Some(OutputVector::Dense(vector)) => &vector.data,
            None if output.indices.is_none() && output.vectors_count.is_none() => &output.data,
            _ => return None,
        };
        (!data.is_empty()).then(|| data.clone())
    }

    /// Convert Qdrant point to document
    fn point_to_doc(&self, point: &RetrievedPoint) -> VectorResult<Document> {
        let payload = &point.payload;
        let created_at = Self::read_timestamp(payload, "created_at")?;
        let updated_at = Self::read_timestamp(payload, "updated_at")?;

        let id_str = Self::extract_uuid(&point.id)
            .ok_or_else(|| VectorError::not_found("point without id"))?;

        let id = Uuid::parse_str(&id_str)
            .map_err(|e| VectorError::backend("qdrant", format!("Invalid UUID: {}", e)))?;

        let vector = Self::extract_vector(&point.vectors).ok_or_else(|| {
            VectorError::storage("Qdrant point must have exactly one nonempty dense vector")
        })?;
        if vector.len() != self.config.dimension {
            return Err(VectorError::storage(format!(
                "Qdrant point has {} vector dimensions, expected {}",
                vector.len(),
                self.config.dimension
            )));
        }

        let content = Self::get_string_value(payload, "content").unwrap_or_default();

        let room_id =
            Self::get_string_value(payload, "room_id").and_then(|s| Uuid::parse_str(&s).ok());

        let user_id =
            Self::get_string_value(payload, "user_id").and_then(|s| Uuid::parse_str(&s).ok());

        let message_id =
            Self::get_string_value(payload, "message_id").and_then(|s| Uuid::parse_str(&s).ok());

        let tags = Self::get_list_value(payload, "tags");

        let metadata = DocumentMetadata {
            room_id,
            user_id,
            message_id,
            tags,
            extra: HashMap::new(),
        };

        Ok(Document {
            id,
            vector: Vector::new(vector),
            metadata,
            content,
            created_at,
            updated_at,
        })
    }
}

#[async_trait]
impl VectorStore for QdrantVectorStore {
    async fn upsert(&self, document: Document) -> VectorResult<Uuid> {
        if document.vector.dimensions != self.config.dimension {
            return Err(VectorError::invalid_dimension(
                self.config.dimension,
                document.vector.dimensions,
            ));
        }

        let point = self.doc_to_point(&document)?;
        let id = document.id;

        self.client
            .upsert_points(UpsertPointsBuilder::new(
                &self.config.collection_name,
                vec![point],
            ))
            .await
            .map_err(|e| VectorError::backend("qdrant", e.to_string()))?;

        debug!(id = %id, "Document upserted to Qdrant");
        Ok(id)
    }

    async fn upsert_batch(&self, documents: Vec<Document>) -> VectorResult<BatchResult> {
        let mut result = BatchResult::new();
        let mut points = Vec::with_capacity(documents.len());

        for doc in documents {
            if doc.vector.dimensions != self.config.dimension {
                result.add_failure(
                    doc.id,
                    format!(
                        "Invalid dimension: expected {}, got {}",
                        self.config.dimension, doc.vector.dimensions
                    ),
                );
            } else {
                match self.doc_to_point(&doc) {
                    Ok(point) => {
                        result.add_success(doc.id);
                        points.push(point);
                    }
                    Err(e) => {
                        result.add_failure(doc.id, e.to_string());
                    }
                }
            }
        }

        if !points.is_empty() {
            self.client
                .upsert_points(UpsertPointsBuilder::new(
                    &self.config.collection_name,
                    points,
                ))
                .await
                .map_err(|e| VectorError::backend("qdrant", e.to_string()))?;
        }

        Ok(result)
    }

    async fn get(&self, id: Uuid) -> VectorResult<Document> {
        let point_ids = vec![PointId {
            point_id_options: Some(PointIdOptions::Uuid(id.to_string())),
        }];

        let response = self
            .client
            .get_points(
                GetPointsBuilder::new(&self.config.collection_name, point_ids.clone())
                    .with_vectors(true)
                    .with_payload(true),
            )
            .await
            .map_err(|e| VectorError::backend("qdrant", e.to_string()))?;

        let point = response
            .result
            .into_iter()
            .next()
            .ok_or_else(|| VectorError::not_found_uuid(id))?;

        self.point_to_doc(&point)
    }

    async fn get_batch(&self, ids: Vec<Uuid>) -> VectorResult<Vec<Document>> {
        let point_ids: Vec<PointId> = ids
            .iter()
            .map(|id| PointId {
                point_id_options: Some(PointIdOptions::Uuid(id.to_string())),
            })
            .collect();

        let response = self
            .client
            .get_points(
                GetPointsBuilder::new(&self.config.collection_name, point_ids)
                    .with_vectors(true)
                    .with_payload(true),
            )
            .await
            .map_err(|e| VectorError::backend("qdrant", e.to_string()))?;

        let mut docs = Vec::with_capacity(response.result.len());
        for point in response.result {
            match self.point_to_doc(&point) {
                Ok(doc) => docs.push(doc),
                Err(error @ VectorError::StorageError { .. }) => return Err(error),
                Err(e) => {
                    warn!(error = %e, "Failed to convert point to document");
                }
            }
        }

        Ok(docs)
    }

    async fn delete(&self, id: Uuid) -> VectorResult<()> {
        let point_ids = vec![PointId {
            point_id_options: Some(PointIdOptions::Uuid(id.to_string())),
        }];

        self.client
            .delete_points(DeletePointsBuilder::new(&self.config.collection_name).points(point_ids))
            .await
            .map_err(|e| VectorError::backend("qdrant", e.to_string()))?;

        debug!(id = %id, "Document deleted from Qdrant");
        Ok(())
    }

    async fn delete_batch(&self, ids: Vec<Uuid>) -> VectorResult<BatchResult> {
        let point_ids: Vec<PointId> = ids
            .iter()
            .map(|id| PointId {
                point_id_options: Some(PointIdOptions::Uuid(id.to_string())),
            })
            .collect();

        self.client
            .delete_points(DeletePointsBuilder::new(&self.config.collection_name).points(point_ids))
            .await
            .map_err(|e| VectorError::backend("qdrant", e.to_string()))?;

        let mut result = BatchResult::new();
        for id in ids {
            result.add_success(id);
        }

        Ok(result)
    }

    async fn search(&self, query: SearchQuery) -> VectorResult<Vec<SearchResult>> {
        query.validate().map_err(VectorError::invalid_query)?;

        let mut query_builder = QueryPointsBuilder::new(&self.config.collection_name)
            .query(query.vector.data.clone())
            .limit(query.limit as u64)
            .with_vectors(true)
            .with_payload(true);

        if let Some(min_score) = query.min_score {
            query_builder = query_builder.score_threshold(min_score);
        }

        if let Some(filter) = &query.filter {
            if let Some(qdrant_filter) = self.build_qdrant_filter(filter) {
                query_builder = query_builder.filter(qdrant_filter);
            }
        }

        let response = self
            .client
            .query(query_builder)
            .await
            .map_err(|e| VectorError::search_failed(e.to_string()))?;

        let mut search_results = Vec::with_capacity(response.result.len());
        for scored_point in response.result {
            let score = scored_point.score;
            let point = RetrievedPoint {
                id: scored_point.id,
                payload: scored_point.payload,
                vectors: scored_point.vectors,
                shard_key: None,
                order_value: None,
            };
            match self.point_to_doc(&point) {
                Ok(doc) => search_results.push(SearchResult::new(doc, score)),
                Err(error @ VectorError::StorageError { .. }) => return Err(error),
                Err(e) => {
                    warn!(error = %e, "Failed to convert search result");
                }
            }
        }

        Ok(search_results)
    }

    async fn count(&self) -> VectorResult<usize> {
        let result = self
            .client
            .collection_info(&self.config.collection_name)
            .await
            .map_err(|e| VectorError::backend("qdrant", e.to_string()))?;

        let count = result.result.and_then(|r| r.points_count).unwrap_or(0);

        Ok(count as usize)
    }

    async fn exists(&self, id: Uuid) -> VectorResult<bool> {
        let point_ids = vec![PointId {
            point_id_options: Some(PointIdOptions::Uuid(id.to_string())),
        }];

        let response = self
            .client
            .get_points(
                GetPointsBuilder::new(&self.config.collection_name, point_ids)
                    .with_vectors(false)
                    .with_payload(false),
            )
            .await
            .map_err(|e| VectorError::backend("qdrant", e.to_string()))?;

        Ok(!response.result.is_empty())
    }

    fn dimension(&self) -> usize {
        self.config.dimension
    }

    fn backend_name(&self) -> &'static str {
        "qdrant"
    }
}

impl QdrantVectorStore {
    /// Build Qdrant filter from SearchFilter
    fn build_qdrant_filter(
        &self,
        filter: &crate::types::SearchFilter,
    ) -> Option<qdrant_client::qdrant::Filter> {
        use qdrant_client::qdrant::{FieldCondition, Filter, Range};

        let mut conditions: Vec<Condition> = Vec::new();

        if let Some(room_id) = filter.room_id {
            conditions.push(Condition::matches("room_id", room_id.to_string()));
        }

        if let Some(user_id) = filter.user_id {
            conditions.push(Condition::matches("user_id", user_id.to_string()));
        }

        for tag in &filter.tags {
            conditions.push(Condition::matches("tags", tag.clone()));
        }

        if let Some(ref time_range) = filter.time_range {
            let start_ts = time_range.start.unix_timestamp();
            let end_ts = time_range.end.unix_timestamp();

            conditions.push(Condition::from(FieldCondition {
                key: "created_at".to_string(),
                r#match: None,
                range: Some(Range {
                    gte: Some(start_ts as f64),
                    lte: Some(end_ts as f64),
                    ..Default::default()
                }),
                geo_bounding_box: None,
                geo_radius: None,
                values_count: None,
                is_empty: None,
                is_null: None,
                geo_polygon: None,
                datetime_range: None,
            }));
        }

        if conditions.is_empty() {
            None
        } else {
            Some(Filter {
                should: Vec::new(),
                min_should: None,
                must: conditions,
                must_not: Vec::new(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use qdrant_client::qdrant::{
        DenseVector, NamedVectorsOutput, SparseVector, VectorOutput, VectorsOutput,
    };

    fn decode_vector(options: VectorsOptions) -> Option<Vec<f32>> {
        QdrantVectorStore::extract_vector(&Some(VectorsOutput {
            vectors_options: Some(options),
        }))
    }

    proptest! {
        #[test]
        #[allow(deprecated)]
        fn legacy_and_current_dense_vectors_preserve_finite_components(
            data in prop::collection::vec(any::<f32>().prop_filter("finite value", |v| v.is_finite()), 1..64)
        ) {
            let legacy = VectorOutput {
                data: data.clone(),
                ..VectorOutput::default()
            };
            let current = VectorOutput {
                vector: Some(OutputVector::Dense(DenseVector { data: data.clone() })),
                ..VectorOutput::default()
            };
            let bits = |components: Vec<f32>| components.into_iter().map(f32::to_bits).collect::<Vec<_>>();
            let expected = bits(data);
            for vector in [legacy, current] {
                let unnamed = decode_vector(VectorsOptions::Vector(vector.clone()));
                let named = decode_vector(VectorsOptions::Vectors(NamedVectorsOutput {
                    vectors: HashMap::from([("example".to_owned(), vector)]),
                }));
                prop_assert_eq!(unnamed.map(bits), Some(expected.clone()));
                prop_assert_eq!(named.map(bits), Some(expected.clone()));
            }
        }
    }

    #[test]
    #[allow(deprecated)]
    fn vector_output_rejects_missing_empty_sparse_and_multiple_vectors() {
        let sparse = VectorOutput {
            vector: Some(OutputVector::Sparse(SparseVector {
                values: vec![1.0],
                indices: vec![0],
            })),
            ..VectorOutput::default()
        };
        let legacy_multi = VectorOutput {
            data: vec![1.0, 0.0, 0.0],
            vectors_count: Some(1),
            ..VectorOutput::default()
        };
        let empty = VectorOutput {
            vector: Some(OutputVector::Dense(DenseVector { data: vec![] })),
            ..VectorOutput::default()
        };
        for vector in [sparse, legacy_multi, empty, VectorOutput::default()] {
            assert_eq!(decode_vector(VectorsOptions::Vector(vector)), None);
        }
        assert_eq!(QdrantVectorStore::extract_vector(&None), None);

        let dense = VectorOutput {
            vector: Some(OutputVector::Dense(DenseVector { data: vec![1.0] })),
            ..VectorOutput::default()
        };
        let multiple = VectorsOptions::Vectors(NamedVectorsOutput {
            vectors: HashMap::from([
                ("first".to_owned(), dense.clone()),
                ("second".to_owned(), dense),
            ]),
        });
        assert_eq!(decode_vector(multiple), None);
    }

    #[test]
    fn payload_timestamps_keep_legacy_leap_seconds_and_reject_invalid_values() {
        let mut payload = Payload::new();
        payload.insert("created_at", "2016-12-31T23:59:60.125+00:00");
        payload.insert("invalid_timestamp", "2026-13-01T00:00:00Z");
        payload.insert("updated_at", "2026-01-01T01:00:00.123400+01:00");
        payload.insert("wrong_type", 77_i64);
        let payload = payload.into();

        for field in ["invalid_timestamp", "wrong_type"] {
            assert!(matches!(
                QdrantVectorStore::read_timestamp(&payload, field),
                Err(VectorError::StorageError { .. })
            ));
        }
        assert!(QdrantVectorStore::read_timestamp(&payload, "missing").is_ok());
        assert_eq!(
            format_rfc3339(QdrantVectorStore::read_timestamp(&payload, "created_at").unwrap()),
            "2016-12-31T23:59:60.125+00:00"
        );
        assert_eq!(
            format_rfc3339(QdrantVectorStore::read_timestamp(&payload, "updated_at").unwrap()),
            "2026-01-01T00:00:00.123400+00:00"
        );
    }

    #[tokio::test]
    async fn test_qdrant_config() {
        let config = QdrantConfig::new("http://localhost:6334", "test_collection", 512);
        assert_eq!(config.url, "http://localhost:6334");
        assert_eq!(config.collection_name, "test_collection");
        assert_eq!(config.dimension, 512);
    }

    #[tokio::test]
    #[ignore = "requires a live Qdrant server at NEXIS_QDRANT_URL"]
    async fn qdrant_round_trips_legacy_leap_seconds_and_reports_invalid_timestamps() {
        let url = std::env::var("NEXIS_QDRANT_URL").expect("set the Qdrant gRPC URL");
        let collection = format!("test_{}", Uuid::new_v4());
        let config = QdrantConfig::new(&url, &collection, 3);
        let store = QdrantVectorStore::new(config).await.unwrap();

        let original_id = Uuid::new_v4();
        let mut payload = Payload::new();
        payload.insert("content", "legacy content");
        payload.insert("created_at", "2017-01-01T05:29:60.125+05:30");
        payload.insert("updated_at", "2017-01-01T01:00:00.123400+01:00");
        store
            .client
            .upsert_points(
                UpsertPointsBuilder::new(
                    &collection,
                    vec![PointStruct::new(
                        original_id.to_string(),
                        vec![1.0, 0.0, 0.0],
                        payload.clone(),
                    )],
                )
                .wait(true),
            )
            .await
            .unwrap();

        let leap = "2016-12-31T23:59:60.125+00:00";
        let updated = "2017-01-01T00:00:00.123400+00:00";
        let check = |document: &Document| {
            assert_eq!(document.id, original_id);
            assert_eq!(document.content, "legacy content");
            assert_eq!(document.vector.data, [1.0, 0.0, 0.0]);
            assert_eq!(format_rfc3339(document.created_at), leap);
            assert_eq!(format_rfc3339(document.updated_at), updated);
        };
        let mut document = store.get(original_id).await.unwrap();
        check(&document);
        let batch = store.get_batch(vec![original_id]).await.unwrap();
        assert_eq!(batch.len(), 1);
        check(&batch[0]);
        let query = || SearchQuery::new(Vector::new(vec![1.0, 0.0, 0.0]));
        let results = store.search(query()).await.unwrap();
        assert_eq!(results.len(), 1);
        check(&results[0].document);

        document.id = Uuid::new_v4();
        let copy_id = store.upsert(document).await.unwrap();
        let copy = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let retrieved = store
                    .client
                    .get_points(
                        GetPointsBuilder::new(
                            &collection,
                            vec![PointId::from(copy_id.to_string())],
                        )
                        .with_payload(true),
                    )
                    .await
                    .unwrap();
                if let Some(point) = retrieved.result.into_iter().next() {
                    break point;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("rewritten point should be visible in Qdrant");
        assert_eq!(
            QdrantVectorStore::get_string_value(&copy.payload, "created_at").as_deref(),
            Some(leap)
        );
        assert_eq!(
            QdrantVectorStore::get_string_value(&copy.payload, "updated_at").as_deref(),
            Some(updated)
        );

        let invalid_id = Uuid::new_v4();
        payload.insert("created_at", "legacy-record-with-invalid-timestamp");
        store
            .client
            .upsert_points(
                UpsertPointsBuilder::new(
                    &collection,
                    vec![PointStruct::new(
                        invalid_id.to_string(),
                        vec![1.0, 0.0, 0.0],
                        payload,
                    )],
                )
                .wait(true),
            )
            .await
            .unwrap();
        assert!(matches!(
            store.get(invalid_id).await,
            Err(VectorError::StorageError { .. })
        ));
        assert!(matches!(
            store.get_batch(vec![original_id, invalid_id]).await,
            Err(VectorError::StorageError { .. })
        ));
        assert!(matches!(
            store.search(query()).await,
            Err(VectorError::StorageError { .. })
        ));

        store.client.delete_collection(&collection).await.unwrap();
    }
}
