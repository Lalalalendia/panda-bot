use panda_promo::book_card::{
    fallback_preview, render_card, revalidate_preview, CardError, CardMode, MediaOutcome,
    MediaReference, PhotoFormat, PreparedCover, PublicBook, PublicOrigin, Rating, Visibility,
    CAPTION_LIMIT, TEXT_LIMIT,
};

const NOW: u64 = 20;
const BOT: i64 = 7;

fn origin() -> Result<PublicOrigin, CardError> {
    PublicOrigin::from_config("https://books.example").ok_or(CardError::NonCanonicalLink)
}

fn book() -> PublicBook<'static> {
    PublicBook {
        id: 8,
        revision: 3,
        visibility: Visibility::PublicBasic,
        canonical_url: "https://books.example/books/8",
        title: "Книга",
        description: "Описание",
        published_chapters: Some(0),
        work_rating: None,
        cover_revision: Some(4),
        observed_at: 15,
        valid_until: 25,
    }
}

fn cover() -> PreparedCover {
    PreparedCover {
        book_id: 8,
        revision: 4,
        public_verified: true,
        format: PhotoFormat::Jpeg,
        bytes: 100_000,
        width: 600,
        height: 900,
        reference: MediaReference::PreparedBytes(12),
    }
}

#[test]
fn public_zero_chapter_book_has_text_card() -> Result<(), CardError> {
    let preview = render_card(&origin()?, &book(), BOT, None, NOW)?;
    assert_eq!(preview.mode(), CardMode::Text);
    assert!(preview.html().contains("Опубликовано глав: 0"));
    assert_eq!(preview.button_url(), "https://books.example/books/8");
    assert!(!preview.html().contains("Оценка"));
    Ok(())
}

#[test]
fn missing_statistics_are_not_zero() -> Result<(), CardError> {
    let mut value = book();
    value.published_chapters = None;
    let preview = render_card(&origin()?, &value, BOT, None, NOW)?;
    assert!(!preview.html().contains("Опубликовано глав"));
    assert!(!preview.html().contains("Оценка"));
    Ok(())
}

#[test]
fn rating_uses_verified_public_scale() -> Result<(), CardError> {
    let mut value = book();
    value.work_rating = Some(Rating {
        hundredths: 435,
        votes: 10,
    });
    let preview = render_card(&origin()?, &value, BOT, None, NOW)?;
    assert!(preview.html().contains("4.35/5 (голосов: 10)"));
    for (hundredths, votes) in [(0, 0), (99, 1), (501, 1), (400, 0)] {
        value.work_rating = Some(Rating { hundredths, votes });
        let preview = render_card(&origin()?, &value, BOT, None, NOW)?;
        assert!(!preview.html().contains("Оценка"));
    }
    Ok(())
}

#[test]
fn nonpublic_and_age_restricted_books_never_render() -> Result<(), CardError> {
    let origin = origin()?;
    for visibility in [
        Visibility::Private,
        Visibility::Held,
        Visibility::PendingDeletion,
        Visibility::Deleted,
        Visibility::Adult,
        Visibility::ProAdult,
        Visibility::Unknown,
    ] {
        let value = PublicBook {
            visibility,
            ..book()
        };
        assert_eq!(
            render_card(&origin, &value, BOT, Some(cover()), NOW),
            Err(CardError::Unavailable)
        );
    }
    Ok(())
}

#[test]
fn stale_and_future_facts_fail_closed() -> Result<(), CardError> {
    let origin = origin()?;
    assert_eq!(
        render_card(&origin, &book(), BOT, None, 14),
        Err(CardError::StaleEvidence)
    );
    assert_eq!(
        render_card(&origin, &book(), BOT, None, 25),
        Err(CardError::StaleEvidence)
    );
    Ok(())
}

#[test]
fn canonical_url_is_exact_and_bound_to_book() -> Result<(), CardError> {
    let origin = origin()?;
    for canonical_url in [
        "http://books.example/books/8",
        "https://books.example.evil.example/books/8",
        "https://books.example@evil.example/books/8",
        "https://books.example/books/9",
        "https://books.example/books/08",
        "https://books.example/books/8?key=private",
        "https://books.example/books/8#fragment",
        "https://books.example/books/8/",
    ] {
        let value = PublicBook {
            canonical_url,
            ..book()
        };
        assert_eq!(
            render_card(&origin, &value, BOT, None, NOW),
            Err(CardError::NonCanonicalLink)
        );
    }
    Ok(())
}

#[test]
fn configured_origin_rejects_noncanonical_authorities() {
    for invalid in [
        "http://books.example",
        "https://books.example/",
        "https://books.example/path",
        "https://books.example:443",
        "https://user@books.example",
        "https://127.0.0.1",
        "https://books..example",
        "https://-books.example",
        "https://books.example?x=1",
        "https://books.example\\evil",
    ] {
        assert!(PublicOrigin::from_config(invalid).is_none());
    }
}

#[test]
fn title_and_description_are_escaped_without_raw_html() -> Result<(), CardError> {
    let value = PublicBook {
        title: "А & <b>😀</b>",
        description: "<a href=\"https://evil.example\">текст</a>",
        published_chapters: None,
        ..book()
    };
    let preview = render_card(&origin()?, &value, BOT, None, NOW)?;
    assert!(preview
        .html()
        .starts_with("<b>А &amp; &lt;b&gt;😀&lt;/b&gt;</b>"));
    assert!(preview.html().contains("&lt;a href=&quot;"));
    assert!(!preview.html().contains("<a "));
    assert_eq!(
        preview.visible_units(),
        value.title.encode_utf16().count() + 2 + value.description.encode_utf16().count()
    );
    Ok(())
}

#[test]
fn invalid_text_and_empty_title_rejected() -> Result<(), CardError> {
    let origin = origin()?;
    for title in [" ", "\0", "Spoof\u{202e}"] {
        let value = PublicBook { title, ..book() };
        assert_eq!(
            render_card(&origin, &value, BOT, None, NOW),
            Err(CardError::InvalidText)
        );
    }
    Ok(())
}

#[test]
fn both_telegram_budgets_handle_emoji_and_entities() -> Result<(), CardError> {
    let title = "😀".repeat(300);
    let description = "<&😀".repeat(3000);
    let value = PublicBook {
        title: &title,
        description: &description,
        ..book()
    };
    let origin = origin()?;
    let photo = render_card(&origin, &value, BOT, Some(cover()), NOW)?;
    let text = render_card(&origin, &value, BOT, None, NOW)?;
    assert!(photo.visible_units() <= CAPTION_LIMIT);
    assert!(text.visible_units() <= TEXT_LIMIT);
    assert!(text.visible_units() > photo.visible_units());
    assert!(photo.html().contains('…'));
    assert!(text.html().contains("&lt;&amp;😀"));
    assert!(photo.html().contains("Опубликовано глав: 0"));
    Ok(())
}

#[test]
fn validated_current_cover_selects_photo() -> Result<(), CardError> {
    let preview = render_card(&origin()?, &book(), BOT, Some(cover()), NOW)?;
    assert_eq!(preview.mode(), CardMode::Photo(cover()));
    Ok(())
}

#[test]
fn absent_or_invalid_cover_falls_back_before_any_send() -> Result<(), CardError> {
    let origin = origin()?;
    for media in [
        PreparedCover {
            public_verified: false,
            ..cover()
        },
        PreparedCover {
            revision: 5,
            ..cover()
        },
        PreparedCover {
            book_id: 9,
            ..cover()
        },
        PreparedCover {
            format: PhotoFormat::Unsupported,
            ..cover()
        },
        PreparedCover {
            bytes: 10_000_001,
            ..cover()
        },
        PreparedCover {
            width: u32::MAX,
            height: u32::MAX,
            ..cover()
        },
        PreparedCover {
            width: 1,
            height: 21,
            ..cover()
        },
        PreparedCover {
            width: 0,
            ..cover()
        },
        PreparedCover {
            reference: MediaReference::PreparedBytes(0),
            ..cover()
        },
    ] {
        let preview = render_card(&origin, &book(), BOT, Some(media), NOW)?;
        assert_eq!(preview.mode(), CardMode::Text);
    }
    let value = PublicBook {
        cover_revision: None,
        ..book()
    };
    let preview = render_card(&origin, &value, BOT, Some(cover()), NOW)?;
    assert_eq!(preview.mode(), CardMode::Text);
    Ok(())
}

#[test]
fn photo_size_and_ratio_at_boundary() -> Result<(), CardError> {
    let media = PreparedCover {
        width: 9500,
        height: 500,
        bytes: 10_000_000,
        ..cover()
    };
    let preview = render_card(&origin()?, &book(), BOT, Some(media), NOW)?;
    assert_eq!(preview.mode(), CardMode::Photo(media));
    let media = PreparedCover {
        width: 20,
        height: 1,
        ..cover()
    };
    let preview = render_card(&origin()?, &book(), BOT, Some(media), NOW)?;
    assert_eq!(preview.mode(), CardMode::Photo(media));
    Ok(())
}

#[test]
fn file_cache_cannot_cross_bot_identity() -> Result<(), CardError> {
    let origin = origin()?;
    let media = PreparedCover {
        reference: MediaReference::BotCache {
            bot_id: BOT,
            reference: 10,
        },
        ..cover()
    };
    let local = render_card(&origin, &book(), BOT, Some(media), NOW)?;
    assert_eq!(local.mode(), CardMode::Photo(media));
    let foreign = render_card(&origin, &book(), 9, Some(media), NOW)?;
    assert_eq!(foreign.mode(), CardMode::Text);
    Ok(())
}

#[test]
fn changing_content_revision_or_media_invalidates_preview() -> Result<(), CardError> {
    let origin = origin()?;
    let approved = render_card(&origin, &book(), BOT, Some(cover()), NOW)?;
    let current = render_card(&origin, &book(), BOT, Some(cover()), NOW + 1)?;
    assert_eq!(revalidate_preview(&approved, &current), Ok(()));
    let value = PublicBook {
        revision: 4,
        ..book()
    };
    let changed = render_card(&origin, &value, BOT, Some(cover()), NOW)?;
    assert_eq!(
        revalidate_preview(&approved, &changed),
        Err(CardError::PreviewChanged)
    );
    let changed = render_card(&origin, &book(), BOT, None, NOW)?;
    assert_eq!(
        revalidate_preview(&approved, &changed),
        Err(CardError::PreviewChanged)
    );
    let value = PublicBook {
        description: "Изменено",
        ..book()
    };
    let changed = render_card(&origin, &value, BOT, Some(cover()), NOW)?;
    assert_eq!(
        revalidate_preview(&approved, &changed),
        Err(CardError::PreviewChanged)
    );
    Ok(())
}

#[test]
fn definitive_media_rejection_allows_same_content_only() -> Result<(), CardError> {
    let origin = origin()?;
    let approved = render_card(&origin, &book(), BOT, Some(cover()), NOW)?;
    let fresh = render_card(&origin, &book(), BOT, Some(cover()), NOW + 1)?;
    let fallback = fallback_preview(&approved, &fresh, MediaOutcome::DefinitiveMediaRejection)?;
    assert_eq!(fallback.mode(), CardMode::Text);
    assert_eq!(fallback.html(), approved.html());
    assert_eq!(fallback.button_url(), approved.button_url());
    for outcome in [
        MediaOutcome::Unknown,
        MediaOutcome::Confirmed,
        MediaOutcome::DefinitiveOtherRejection,
    ] {
        assert_eq!(
            fallback_preview(&approved, &fresh, outcome),
            Err(CardError::FallbackNotAllowed)
        );
    }
    assert_eq!(
        fallback_preview(&fallback, &fallback, MediaOutcome::DefinitiveMediaRejection),
        Err(CardError::FallbackNotAllowed)
    );
    Ok(())
}

#[test]
fn fallback_cannot_bypass_changed_preview() -> Result<(), CardError> {
    let origin = origin()?;
    let approved = render_card(&origin, &book(), BOT, Some(cover()), NOW)?;
    let value = PublicBook {
        revision: 4,
        ..book()
    };
    let fresh = render_card(&origin, &value, BOT, Some(cover()), NOW)?;
    assert_eq!(
        fallback_preview(&approved, &fresh, MediaOutcome::DefinitiveMediaRejection),
        Err(CardError::PreviewChanged)
    );
    Ok(())
}
