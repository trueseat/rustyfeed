use crate::source::normalize_link;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Mikroblog,
    News,
    Reddit,
    Custom,
}

/// One feed entry.
#[derive(Clone, Debug, PartialEq)]
pub struct FeedItem {
    pub id: String,
    pub title: String,
    pub link: String,
    pub source: String,
    pub summary: String,
    pub published_millis: i64,
    pub category: Category,
    pub author: String,
    pub tags: Vec<String>,
    /// Upvotes/score when the source provides it, else 0.
    pub score: i32,
    pub image_url: String,
}

impl Default for FeedItem {
    fn default() -> Self {
        FeedItem {
            id: String::new(),
            title: String::new(),
            link: String::new(),
            source: String::new(),
            summary: String::new(),
            published_millis: 0,
            category: Category::Custom,
            author: String::new(),
            tags: Vec::new(),
            score: 0,
            image_url: String::new(),
        }
    }
}

impl FeedItem {
    pub fn with_category(mut self, category: Category) -> Self {
        self.category = category;
        self
    }

    /// Stable local key for read/saved state.
    pub fn key(&self) -> String {
        let k = normalize_link(&self.link);
        if k.is_empty() {
            format!("{}\n{}", self.source, self.title).to_lowercase()
        } else {
            k
        }
    }
}
