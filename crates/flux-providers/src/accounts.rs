//! The accounts people sign in to on a platform's own page: whose they are and whether they still hold.

use std::collections::HashMap;

use flux_auth::{LocalAuthStore, SecretStore};
use flux_core::*;
use serde::Serialize;
use serde_json::Value;

use crate::json::{first_text, text};

/// A site people sign in to in a web view, and the cookie that says they did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Site {
    pub platform: &'static str,
    /// Its cookies are of this domain and those under it.
    pub domain: &'static str,
    pub session: &'static str,
}

pub const SITES: [Site; 7] = [
    Site { platform: "bilibili", domain: "bilibili.com", session: "SESSDATA" },
    Site { platform: "douyin", domain: "douyin.com", session: "sessionid" },
    Site { platform: "tiktok", domain: "tiktok.com", session: "sessionid" },
    Site { platform: "hongguo", domain: "hongguoduanju.com", session: "sessionid" },
    Site { platform: "fanqie", domain: "fanqienovel.com", session: "sessionid" },
    Site { platform: "ximalaya", domain: "ximalaya.com", session: "1&_token" },
    // Its page keeps no cookie but a token, which is saved as one.
    Site { platform: "renren", domain: "yichengwlkj.com", session: "token" },
];

impl Site {
    pub fn of(platform: &str) -> FluxResult<Self> {
        let found = SITES.into_iter().find(|s| s.platform == platform);
        found.ok_or_else(|| FluxError::InvalidArgument(format!("{platform} 不能登录")))
    }

    pub fn owns(&self, domain: &str) -> bool {
        let domain = domain.trim_start_matches('.');
        domain.strip_suffix(self.domain).is_some_and(|sub| sub.is_empty() || sub.ends_with('.'))
    }

    /// The `Cookie` header of a browser's `(domain, name, value)` cookies; `None` while nobody is signed in.
    pub fn header(&self, cookies: &[(String, String, String)]) -> Option<String> {
        let own: Vec<_> = cookies.iter().filter(|(domain, ..)| self.owns(domain)).collect();
        let signed_in = own.iter().any(|(_, name, value)| name == self.session && !value.is_empty());
        signed_in.then(|| own.iter().map(|(_, name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("; "))
    }

    /// Whether a pasted `Cookie` header is of somebody signed in.
    pub fn accepts(&self, header: &str) -> bool {
        self.session_of(header).is_some()
    }

    /// What says who is signed in, out of a `Cookie` header.
    pub fn session_of<'a>(&self, header: &'a str) -> Option<&'a str> {
        let mut all = header.split(';').filter_map(|c| c.trim().split_once('='));
        all.find(|(name, value)| *name == self.session && !value.is_empty()).map(|(_, value)| value)
    }
}

/// The headers that say who asks, none for a visitor.
pub fn signed_in(auth: &LocalAuthStore, platform: &str) -> HashMap<String, String> {
    let cookie = auth.get(&format!("{platform}_cookie")).ok().flatten();
    cookie.into_iter().map(|c| ("Cookie".to_string(), c)).collect()
}

/// Whose account it is. Empty where the platform does not tell.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Profile {
    pub name: String,
    pub avatar: String,
    /// Its membership and level.
    pub note: String,
}

/// From 哔哩哔哩's `nav`; `None` once the login has expired.
pub fn bilibili_profile(json: &Value) -> Option<Profile> {
    let data = json.get("data")?;
    (data.get("isLogin").and_then(Value::as_bool) == Some(true)).then(|| {
        let vip = Some(first_text(data, &["/vip_label/text", "/vip/label/text"])).filter(|v| !v.is_empty());
        let level = Some(text(data, "/level_info/current_level")).filter(|l| !l.is_empty()).map(|l| format!("{l} 级"));
        Profile {
            name: text(data, "/uname"),
            avatar: https(&text(data, "/face")),
            note: vip.into_iter().chain(level).collect::<Vec<_>>().join(" · "),
        }
    })
}

/// From 抖音's own profile; `None` once the login has expired.
pub fn douyin_profile(json: &Value) -> Option<Profile> {
    let user = json.get("user").filter(|u| !text(u, "/nickname").is_empty())?;
    let id = first_text(user, &["/unique_id", "/short_id"]);
    Some(Profile {
        name: text(user, "/nickname"),
        avatar: https(&first_text(user, &["/avatar_thumb/url_list/0", "/avatar_medium/url_list/0"])),
        note: if id.is_empty() || id == "0" { String::new() } else { format!("抖音号 {id}") },
    })
}

/// From the `passport` of ByteDance's sites; `None` once the login has expired.
pub fn passport_profile(json: &Value) -> FluxResult<Option<Profile>> {
    if text(json, "/message") == "success" {
        return Ok(Some(Profile {
            name: first_text(json, &["/data/screen_name", "/data/name", "/data/username"]),
            avatar: https(&text(json, "/data/avatar_url")),
            note: String::new(),
        }));
    }
    match text(json, "/data/name").as_str() {
        "session_expired" => Ok(None),
        _ => Err(FluxError::Network(first_text(json, &["/data/description", "/message"]))),
    }
}

/// From 喜马拉雅's `getCurrentUser`; `None` once the login has expired.
pub fn ximalaya_profile(json: &Value) -> FluxResult<Option<Profile>> {
    let name = first_text(json, &["/data/nickname", "/data/nickName"]);
    match text(json, "/ret").as_str() {
        "401" => Ok(None),
        "200" | "0" if !name.is_empty() => Ok(Some(Profile {
            name,
            avatar: https(&first_text(json, &["/data/avatar", "/data/avatarUrl"])),
            note: if json.pointer("/data/isVip").and_then(Value::as_bool) == Some(true) { "会员".to_string() } else { String::new() },
        })),
        ret => Err(FluxError::Network(format!("喜马拉雅没有给出账号资料（{ret}）"))),
    }
}

/// From 人人视频's `profile`.
pub fn renren_profile(json: &Value) -> Profile {
    let user = json.pointer("/data/user").or_else(|| json.get("data")).cloned().unwrap_or_default();
    let medal = user.get("vipMedal").or_else(|| json.pointer("/data/vipMedal")).filter(|m| m.is_object());
    let member = medal.is_some_and(|m| m.get("isExpired").and_then(Value::as_bool) == Some(false));
    let level = Some(text(&user, "/level")).filter(|l| !l.is_empty() && l != "0").map(|l| format!("{l} 级"));
    Profile {
        name: text(&user, "/nickName"),
        avatar: https(&text(&user, "/headImgUrl")),
        note: member.then(|| "会员".to_string()).into_iter().chain(level).collect::<Vec<_>>().join(" · "),
    }
}

fn https(url: &str) -> String {
    match url.strip_prefix("http:").or_else(|| url.starts_with("//").then_some(url)) {
        Some(rest) => format!("https:{rest}"),
        None => url.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cookie(domain: &str, name: &str, value: &str) -> (String, String, String) {
        (domain.to_string(), name.to_string(), value.to_string())
    }

    #[test]
    fn a_login_is_the_session_of_its_own_site() {
        let site = Site::of("douyin").unwrap();
        assert!(site.owns(".douyin.com") && site.owns("www.douyin.com") && !site.owns("notdouyin.com"));
        let mut all = vec![cookie(".douyin.com", "ttwid", "a"), cookie(".tiktok.com", "sessionid", "x")];
        assert_eq!(site.header(&all), None);
        all.push(cookie(".douyin.com", "sessionid", "s"));
        assert_eq!(site.header(&all).as_deref(), Some("ttwid=a; sessionid=s"));
        assert!(site.accepts("a=1; sessionid=2") && !site.accepts("a=1; sessionid=") && !site.accepts("xsessionid=1"));
        assert!(Site::of("youtube").is_err());
        let sound = Site::of("ximalaya").unwrap();
        // A visitor's is there too, but empty.
        assert_eq!(sound.header(&[cookie(".ximalaya.com", "1&_token", "")]), None);
        assert_eq!(sound.session_of("a=1; 1&_token=12&abc="), Some("12&abc="));
    }

    #[test]
    fn tells_who_is_signed_in() {
        let nav = json!({ "data": { "isLogin": true, "uname": "甲", "face": "http://f", "vip_label": { "text": "年度大会员" }, "level_info": { "current_level": 6 } } });
        assert_eq!(bilibili_profile(&nav), Some(Profile { name: "甲".into(), avatar: "https://f".into(), note: "年度大会员 · 6 级".into() }));
        assert_eq!(bilibili_profile(&json!({ "code": -101, "data": { "isLogin": false } })), None);
        assert_eq!(douyin_profile(&json!({ "user": { "nickname": "乙", "unique_id": "yi" } })).unwrap().note, "抖音号 yi");
        assert_eq!(douyin_profile(&json!({ "status_code": 8 })), None);
        let expired = json!({ "message": "error", "data": { "name": "session_expired" } });
        assert_eq!(passport_profile(&expired), Ok(None));
        assert!(passport_profile(&json!({ "message": "error", "data": { "description": "该应用无权限" } })).is_err());
        assert_eq!(passport_profile(&json!({ "message": "success", "data": { "name": "丙" } })).unwrap().unwrap().name, "丙");
        assert_eq!(ximalaya_profile(&json!({ "ret": 401, "msg": "请登录" })), Ok(None));
        let sound = ximalaya_profile(&json!({ "ret": 200, "data": { "uid": 1, "nickname": "丁", "isVip": true } })).unwrap().unwrap();
        assert_eq!((sound.name.as_str(), sound.note.as_str()), ("丁", "会员"));
        assert!(ximalaya_profile(&json!({ "ret": 500 })).is_err());
        let drama = json!({ "data": { "user": { "nickName": "戊", "level": 4 }, "vipMedal": { "isExpired": false } } });
        assert_eq!(renren_profile(&drama).note, "会员 · 4 级");
    }
}
