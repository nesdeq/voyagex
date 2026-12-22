use alloc::string::String;
use alloc::vec::Vec;

use crate::base::lines;
use crate::format::html::{self, Token};

const ITEM: &str = "item";

/// An item of a feed: an article by what its feed says of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    pub title: String,
    pub link: String,
    /// What tells the item from every other, on one line; the link where the feed gives none.
    pub guid: String,
    /// The date as the feed writes it, like `Mon, 14 Dec 2026 15:18:38 +0000`.
    pub published: String,
    pub author: String,
    /// The summary, without its markup.
    pub description: String,
    /// The whole text where the feed gives it, with its markup.
    pub content: String,
    pub categories: Vec<String>,
}

/// The items of an RSS 2.0 feed, in the feed's order.
pub fn items(feed: &str) -> Vec<Item> {
    let mut items = Vec::new();
    let mut item: Option<Item> = None;
    let mut field: Option<(&str, String)> = None;
    for token in html::tokens(feed) {
        match token {
            Token::Open { name, .. } if name == ITEM => item = Some(Item::default()),
            Token::Open { name, .. } if item.is_some() => field = Some((name, String::new())),
            Token::Text(text) => field.iter_mut().for_each(|(_, value)| value.push_str(&html::decode(text))),
            Token::Raw(text) => field.iter_mut().for_each(|(_, value)| value.push_str(text)),
            Token::Close(name) if name == ITEM => {
                items.extend(item.take().map(|item| Item {
                    guid: lines::field(if item.guid.is_empty() { &item.link } else { &item.guid }),
                    ..item
                }));
            }
            Token::Close(name) => {
                if let (Some(item), Some((_, value))) = (item.as_mut(), field.take_if(|(open, _)| *open == name)) {
                    let value = value.trim();
                    match name {
                        "title" => item.title = html::text(value),
                        "link" => item.link = value.into(),
                        "guid" => item.guid = value.into(),
                        "pubDate" => item.published = value.into(),
                        "dc:creator" if item.author.is_empty() => item.author = html::text(value),
                        "description" => item.description = html::text(value),
                        "content:encoded" => item.content = value.into(),
                        "category" => item.categories.push(html::text(value)),
                        _ => {}
                    }
                }
            }
            Token::Open { .. } | Token::Code(_) => {}
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rss version=\"2.0\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n<channel>\n<title>A Feed</title>\n<link>https://example.org/</link>\n<item>\n<title>First &amp; Foremost</title>\n<link>https://example.org/first/</link>\n<dc:creator><![CDATA[A. Writer]]></dc:creator>\n<pubDate>Mon, 14 Dec 2026 15:18:38 +0000</pubDate>\n<guid isPermaLink=\"false\">https://example.org/?p=41</guid>\n<description><![CDATA[<p>What it is <em>about</em>.</p>]]></description>\n<category><![CDATA[Essays]]></category>\n<category>Science</category>\n<content:encoded><![CDATA[<p>All of it.</p>]]></content:encoded>\n<media:content url=\"https://example.org/a.jpg\"><media:credit>Nobody</media:credit></media:content>\n</item>\n<item>\n<title>Second</title>\n<link>https://example.org/second/</link>\n</item>\n</channel>\n</rss>\n";

    #[test]
    fn items_of_a_feed() {
        let items = items(FEED);
        let first = Item {
            title: "First & Foremost".into(),
            link: "https://example.org/first/".into(),
            guid: "https://example.org/?p=41".into(),
            published: "Mon, 14 Dec 2026 15:18:38 +0000".into(),
            author: "A. Writer".into(),
            description: "What it is about.".into(),
            content: "<p>All of it.</p>".into(),
            categories: ["Essays", "Science"].map(String::from).into(),
        };
        assert_eq!(items.len(), 2, "the channel's own title and link are no item");
        assert_eq!(items[0], first, "each field from its element, references resolved, markup taken off");
        assert_eq!(items[1].guid, "https://example.org/second/", "an item without a guid is told by its link");
        let broken = super::items("<item><guid>a\nb</guid></item><item><link>c\r\nd</link></item>");
        assert_eq!([&broken[0].guid, &broken[1].guid], ["a b", "c  d"], "on one line, however the feed breaks it");
        assert_eq!(super::items("<html><body>no feed</body></html>"), [], "a page that is no feed has no items");
    }
}
