//! The many ways in which people hand on where rules are.

use url::Url;

/// The addresses in what was pasted or dropped, if that is what it is: one a line or between spaces.
/// Text with `kazumi:` links or JSON is none.
pub fn all_in(what: &str) -> Vec<String> {
    let what = what.trim().trim_matches(['"', '\'', '<', '>', '`']);
    if what.starts_with(['{', '[']) || what.contains("kazumi:") {
        return vec![];
    }
    let mut found: Vec<String> = what
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| "\"'<>()，。、；".contains(c)))
        .filter(|w| ["http://", "https://", "stremio://"].iter().any(|s| w.get(..s.len()).is_some_and(|h| h.eq_ignore_ascii_case(s))))
        .map(str::to_string)
        .collect();
    // `example.com/rules.json`, as browsers show it.
    if found.is_empty() && !what.contains(char::is_whitespace) && what.split('/').next().is_some_and(|h| h.contains('.') && h.is_ascii()) {
        found.push(format!("https://{what}"));
    }
    found.dedup();
    found
}

/// The files `address` may mean, the likeliest first.
pub fn candidates(address: &str) -> Vec<String> {
    let at = plain(address);
    let Ok(url) = Url::parse(&at) else { return vec![at] };
    let last = url.path().rsplit('/').next().unwrap_or_default().to_string();
    let mut out = vec![];
    if address.starts_with("stremio://") && last != "manifest.json" {
        out.push(within(&url, "manifest.json"));
    }
    // The page on which an addon is set up lies beside its manifest.
    if last == "configure" {
        out.push(at.replacen("/configure", "/manifest.json", 1));
    }
    out.push(at.clone());
    if !last.contains('.') {
        out.push(within(&url, "index.json"));
        out.push(within(&url, "manifest.json"));
    }
    out.dedup();
    out
}

/// GitHub's list of a repository's or folder's files, for an address of one.
pub fn github_listing(address: &str) -> Option<String> {
    let path = address.strip_prefix("https://github.com/")?;
    let parts: Vec<&str> = path.split(['?', '#']).next()?.trim_end_matches('/').split('/').collect();
    match parts.as_slice() {
        [who, what] => Some(format!("https://api.github.com/repos/{who}/{}/contents", what.trim_end_matches(".git"))),
        [who, what, "tree", branch, rest @ ..] => Some(format!("https://api.github.com/repos/{who}/{what}/contents/{}?ref={branch}", rest.join("/"))),
        _ => None,
    }
}

fn within(url: &Url, file: &str) -> String {
    let mut to = url.clone();
    to.set_path(&format!("{}/{file}", url.path().trim_end_matches('/')));
    to.to_string()
}

/// `address` without what is around it: an app's own scheme, a web app's page, a repository's page of a file.
fn plain(address: &str) -> String {
    let at = match address.get(..10) {
        Some(s) if s.eq_ignore_ascii_case("stremio://") => format!("https://{}", &address[10..]),
        _ => address.to_string(),
    };
    // `https://web.stremio.com/#/addons?addon=https%3A%2F%2F…`
    if let Some((_, inner)) = at.split_once("addon=").or_else(|| at.split_once("addonOpen=")) {
        let inner = inner.split('&').next().unwrap_or_default().replace('+', "%2B");
        if let Some((k, _)) = url::form_urlencoded::parse(inner.as_bytes()).next() {
            if k.starts_with("http") {
                return k.into_owned();
            }
        }
    }
    let Ok(url) = Url::parse(&at) else { return at };
    let parts: Vec<&str> = url.path().trim_matches('/').split('/').collect();
    match (url.host_str().unwrap_or_default(), parts.as_slice()) {
        ("github.com", [who, what]) => format!("https://raw.githubusercontent.com/{who}/{}/HEAD", what.trim_end_matches(".git")),
        ("github.com", [who, what, "blob" | "tree" | "raw", rest @ ..]) => format!("https://raw.githubusercontent.com/{who}/{what}/{}", rest.join("/")),
        ("gitee.com" | "codeberg.org", [who, what]) => format!("https://{}/{who}/{what}/raw/HEAD", url.host_str().unwrap_or_default()),
        ("gitee.com", [who, what, "blob" | "tree", rest @ ..]) => format!("https://gitee.com/{who}/{what}/raw/{}", rest.join("/")),
        (_, parts) if parts.windows(2).any(|w| w[0] == "-" && matches!(w[1], "blob" | "tree")) => at.replacen("/-/blob/", "/-/raw/", 1).replacen("/-/tree/", "/-/raw/", 1),
        ("gist.github.com", [who, id]) => format!("https://gist.githubusercontent.com/{who}/{id}/raw"),
        _ => at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_in_text() {
        assert_eq!(all_in(" https://a.example/x.json\nhttps://b.example/y "), ["https://a.example/x.json", "https://b.example/y"]);
        assert_eq!(all_in("看这个：<https://a.example/x>，好用"), Vec::<String>::new());
        assert_eq!(all_in("订阅 https://a.example/x，"), ["https://a.example/x"]);
        assert_eq!(all_in("a.example/x.json"), ["https://a.example/x.json"]);
        assert!(all_in("kazumi://e30= https://a.example").is_empty());
        assert!(all_in("[{}]").is_empty());
        assert!(all_in("随便写的").is_empty());
    }

    #[test]
    fn what_an_address_may_mean() {
        let first = |a: &str| candidates(a)[0].clone();
        assert_eq!(candidates("https://a.example/r/"), ["https://a.example/r/", "https://a.example/r/index.json", "https://a.example/r/manifest.json"]);
        assert_eq!(first("stremio://a.example/manifest.json"), "https://a.example/manifest.json");
        assert_eq!(first("stremio://a.example/x=1"), "https://a.example/x=1/manifest.json");
        assert_eq!(first("https://a.example/x=1/configure"), "https://a.example/x=1/manifest.json");
        assert_eq!(first("https://web.stremio.com/#/addons?addon=https%3A%2F%2Fa.example%2Fmanifest.json"), "https://a.example/manifest.json");
        assert_eq!(first("https://github.com/a/b/blob/main/x.json"), "https://raw.githubusercontent.com/a/b/main/x.json");
        assert_eq!(first("https://github.com/a/b/raw/main/x.json"), "https://raw.githubusercontent.com/a/b/main/x.json");
        assert_eq!(candidates("https://github.com/a/b")[1], "https://raw.githubusercontent.com/a/b/HEAD/index.json");
        assert_eq!(first("https://gitee.com/a/b/blob/master/x.json"), "https://gitee.com/a/b/raw/master/x.json");
        assert_eq!(first("https://gitlab.example/a/b/-/blob/main/x.json"), "https://gitlab.example/a/b/-/raw/main/x.json");
        assert_eq!(first("https://gist.github.com/a/12ab"), "https://gist.githubusercontent.com/a/12ab/raw");
        assert_eq!(github_listing("https://github.com/a/b/tree/main/rules").as_deref(), Some("https://api.github.com/repos/a/b/contents/rules?ref=main"));
    }
}
