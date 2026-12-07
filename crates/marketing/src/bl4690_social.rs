// ---------------------------------------------------------------------------
// BL4690: Row #48 — Social studio (publishing, listening)
// Salesforce Social Studio equivalent: compose and schedule posts to social
// channels and classify inbound mentions. Network access goes through the
// [`SocialPublisher`] trait; tests inject a mock, never the network.
// ---------------------------------------------------------------------------

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use uuid::Uuid;

/// Errors from social operations.
#[derive(Debug, thiserror::Error)]
pub enum SocialError {
    #[error("validation error: {0}")]
    Validation(String),
    #[error("publish failed: {0}")]
    PublishFailed(String),
}

/// A social channel the studio can post to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SocialChannel {
    LinkedIn,
    X,
    Facebook,
    Instagram,
}

impl SocialChannel {
    /// The channel's own post length limit.
    pub fn max_len(self) -> usize {
        match self {
            Self::X => 280,
            _ => 2000,
        }
    }
}

/// A post composed for one channel.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SocialPost {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub channel: SocialChannel,
    pub body: String,
    pub scheduled_at: Option<DateTime<Utc>>,
}

/// A mention picked up by social listening.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Mention {
    pub id: Uuid,
    pub channel: SocialChannel,
    pub author: String,
    pub text: String,
    pub at: DateTime<Utc>,
}

/// The sentiment class of a mention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sentiment {
    Positive,
    Negative,
    Neutral,
}

/// A social platform the studio publishes to and listens on.
pub trait SocialPublisher: Send + Sync {
    /// Publish the post; returns the platform's post id.
    fn publish(&self, post: &SocialPost) -> Result<String, SocialError>;
    /// Mentions on a channel since a time (social listening).
    fn mentions_since(
        &self,
        channel: SocialChannel,
        since: DateTime<Utc>,
    ) -> Result<Vec<Mention>, SocialError>;
}

/// Test double that records publishes and serves a fixed mention list.
#[derive(Default)]
pub struct MockSocialPublisher {
    pub published: Mutex<Vec<SocialPost>>,
    pub mentions: Vec<Mention>,
    pub fail_with: Option<String>,
}

impl SocialPublisher for MockSocialPublisher {
    fn publish(&self, post: &SocialPost) -> Result<String, SocialError> {
        if let Some(msg) = &self.fail_with {
            return Err(SocialError::PublishFailed(msg.clone()));
        }
        self.published.lock().unwrap().push(post.clone());
        Ok(format!("mock-post-{}", post.id))
    }
    fn mentions_since(
        &self,
        _channel: SocialChannel,
        _since: DateTime<Utc>,
    ) -> Result<Vec<Mention>, SocialError> {
        Ok(self.mentions.clone())
    }
}

/// BL4690 row 48: compose a post — the body must fit the channel's limit.
pub fn compose_post(
    tenant_id: Uuid,
    channel: SocialChannel,
    body: &str,
    scheduled_at: Option<DateTime<Utc>>,
) -> Result<SocialPost, SocialError> {
    let body = body.trim();
    if body.is_empty() {
        return Err(SocialError::Validation("a post needs text".into()));
    }
    if body.len() > channel.max_len() {
        return Err(SocialError::Validation(format!(
            "post is {} chars but {} allows at most {}",
            body.len(),
            format!("{channel:?}").to_lowercase(),
            channel.max_len()
        )));
    }
    Ok(SocialPost {
        id: Uuid::new_v4(),
        tenant_id,
        channel,
        body: body.to_string(),
        scheduled_at,
    })
}

/// BL4690 row 48: publish through the trait.
pub fn publish(publisher: &dyn SocialPublisher, post: &SocialPost) -> Result<String, SocialError> {
    publisher.publish(post)
}

/// BL4690 row 48: classify a mention's sentiment with a keyword heuristic.
pub fn classify_sentiment(text: &str) -> Sentiment {
    let t = text.to_lowercase();
    let positive = ["love", "great", "excellent", "thanks", "amazing", "fast"];
    let negative = ["broken", "slow", "hate", "awful", "crash", "refund"];
    let p = positive.iter().filter(|w| t.contains(**w)).count();
    let n = negative.iter().filter(|w| t.contains(**w)).count();
    match (p > 0, n > 0) {
        (true, false) => Sentiment::Positive,
        (false, true) => Sentiment::Negative,
        // mixed or nothing: neutral
        _ => Sentiment::Neutral,
    }
}

/// BL4690 row 48: listen — fetch mentions and classify each.
pub fn listen(
    publisher: &dyn SocialPublisher,
    channel: SocialChannel,
    since: DateTime<Utc>,
) -> Result<Vec<(Mention, Sentiment)>, SocialError> {
    Ok(publisher
        .mentions_since(channel, since)?
        .into_iter()
        .map(|m| {
            let s = classify_sentiment(&m.text);
            (m, s)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BL4690 row 48: composing validates the channel length limits.
    #[test]
    fn bl4690_social_compose_validates_channel_limits() {
        let long = "x".repeat(281);
        let err = compose_post(Uuid::new_v4(), SocialChannel::X, &long, None).unwrap_err();
        assert!(
            matches!(err, SocialError::Validation(_)),
            "X rejects 281 chars"
        );
        // the same text is fine on Facebook (2000)
        assert!(compose_post(Uuid::new_v4(), SocialChannel::Facebook, &long, None).is_ok());
        let err = compose_post(Uuid::new_v4(), SocialChannel::X, "   ", None).unwrap_err();
        assert!(matches!(err, SocialError::Validation(_)));
        let post = compose_post(Uuid::new_v4(), SocialChannel::X, "hello world", None).unwrap();
        assert_eq!(post.body, "hello world");
    }

    /// BL4690 row 48: publishing goes through the trait and the mock records it.
    #[test]
    fn bl4690_social_publish_via_mock() {
        let mock = MockSocialPublisher::default();
        let post =
            compose_post(Uuid::new_v4(), SocialChannel::LinkedIn, "launch day", None).unwrap();
        let remote_id = publish(&mock, &post).unwrap();
        assert!(remote_id.starts_with("mock-post-"));
        assert_eq!(mock.published.lock().unwrap().len(), 1);
        // failure path
        let failing = MockSocialPublisher {
            fail_with: Some("api down".into()),
            ..Default::default()
        };
        let err = publish(&failing, &post).unwrap_err();
        assert!(matches!(err, SocialError::PublishFailed(m) if m == "api down"));
    }

    /// BL4690 row 48: listening classifies mention sentiment.
    #[test]
    fn bl4690_social_listen_classifies_sentiment() {
        let mk = |text: &str| Mention {
            id: Uuid::new_v4(),
            channel: SocialChannel::X,
            author: "u".into(),
            text: text.into(),
            at: Utc::now(),
        };
        let mock = MockSocialPublisher {
            mentions: vec![
                mk("this app is great, love it"),
                mk("it keeps crashing, awful"),
                mk("scheduled a meeting for Tuesday"),
            ],
            ..Default::default()
        };
        let out = listen(
            &mock,
            SocialChannel::X,
            Utc::now() - chrono::Duration::hours(1),
        )
        .unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].1, Sentiment::Positive);
        assert_eq!(out[1].1, Sentiment::Negative);
        assert_eq!(out[2].1, Sentiment::Neutral);
    }
}
