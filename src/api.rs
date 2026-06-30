use serde::Deserialize;
use std::time::Duration;

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct Station {
    pub stationuuid: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub url_resolved: String,
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub countrycode: String,
    #[serde(default)]
    pub codec: String,
    #[serde(default)]
    pub bitrate: i32,
    #[serde(default)]
    pub votes: i32,
    #[serde(default)]
    pub lastcheckok: i32,
}

impl Station {
    pub fn stream_url(&self) -> &str {
        if self.url_resolved.is_empty() { &self.url } else { &self.url_resolved }
    }
}

#[allow(dead_code)]
#[derive(Default)]
pub struct SearchParams {
    pub name: Option<String>,
    pub tag: Option<String>,
    pub countrycode: Option<String>,
    pub order: Option<String>,
    pub reverse: Option<bool>,
    pub limit: Option<u32>,
}

#[allow(dead_code)]
impl SearchParams {
    fn to_query(&self) -> Vec<(&str, String)> {
        let mut pairs = Vec::new();
        if let Some(ref v) = self.name { pairs.push(("name", v.clone())); }
        if let Some(ref v) = self.tag { pairs.push(("tagExact", "true".into())); pairs.push(("tagList", v.clone())); }
        if let Some(ref v) = self.countrycode { pairs.push(("countrycodeExact", "true".into())); pairs.push(("countrycode", v.clone())); }
        if let Some(ref v) = self.order { pairs.push(("order", v.clone())); }
        if let Some(v) = self.reverse { pairs.push(("reverse", v.to_string())); }
        if let Some(v) = self.limit { pairs.push(("limit", v.to_string())); }
        pairs.push(("hidebroken", "true".into()));
        pairs
    }
}

pub struct Client {
    pub http: reqwest::blocking::Client,
    pub server: String,
}

#[allow(dead_code)]
impl Client {
    pub fn new() -> Self {
        Self {
            http: reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(15))
                .user_agent(concat!("ramp/", env!("CARGO_PKG_VERSION")))
                .build()
                .expect("reqwest client"),
            server: String::from("https://de1.api.radio-browser.info"),
        }
    }

    fn search_raw(&self, params: &SearchParams) -> Result<Vec<Station>, reqwest::Error> {
        let url = reqwest::Url::parse_with_params(
            &format!("{}/json/stations/search", self.server),
            &params.to_query(),
        ).expect("url");
        self.http.get(url).send()?.json::<Vec<Station>>()
    }

    pub fn search(&self, name: &str, limit: u32) -> Result<Vec<Station>, reqwest::Error> {
        self.search_raw(&SearchParams {
            name: Some(name.to_string()),
            order: Some("votes".into()),
            reverse: Some(true),
            limit: Some(limit),
            ..Default::default()
        })
    }

    pub fn by_tag(&self, tag: &str, limit: u32) -> Result<Vec<Station>, reqwest::Error> {
        self.search_raw(&SearchParams {
            tag: Some(tag.to_string()),
            order: Some("votes".into()),
            reverse: Some(true),
            limit: Some(limit),
            ..Default::default()
        })
    }

    pub fn top_voted(&self, limit: u32) -> Result<Vec<Station>, reqwest::Error> {
        self.search_raw(&SearchParams {
            order: Some("votes".into()),
            reverse: Some(true),
            limit: Some(limit),
            ..Default::default()
        })
    }

    pub fn trending(&self, limit: u32) -> Result<Vec<Station>, reqwest::Error> {
        self.search_raw(&SearchParams {
            order: Some("clicktrend".into()),
            reverse: Some(true),
            limit: Some(limit),
            ..Default::default()
        })
    }

    pub fn random(&self, limit: u32) -> Result<Vec<Station>, reqwest::Error> {
        self.search_raw(&SearchParams {
            order: Some("random".into()),
            limit: Some(limit),
            ..Default::default()
        })
    }

    pub fn click(&self, uuid: &str) {
        let url = format!("{}/json/url/{}", self.server, uuid);
        let _ = self.http.get(&url).send();
    }
}
