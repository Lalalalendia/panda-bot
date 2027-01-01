use super::*;

fn configs(b: Binding) -> (flood::Config, repeat::Config) {
    let windows = flood::Windows {
        burst: flood::Window {
            seconds: 5,
            max_events: 2,
        },
        sustained: flood::Window {
            seconds: 20,
            max_events: 4,
        },
    };
    let c = community(b);
    (
        flood::Config {
            community: c,
            policy_revision: 1,
            mode: Mode::Automatic,
            categories: flood::Categories {
                publications: Some(windows),
                edits: Some(windows),
                commands: Some(windows),
                callbacks: None,
            },
            max_lateness: 3,
        },
        repeat::Config {
            community: c,
            policy_revision: 1,
            window_seconds: 20,
            max_lateness: 3,
            min_chars: 8,
            campaign_min_chars: 24,
            repeat_threshold: 3,
            campaign_threshold: 3,
        },
    )
}

#[test]
fn actual_stateful_detectors_and_spam_share_one_decision() -> Result<(), Problem> {
    let b = binding(100);
    let mut processor = processor(b)?;
    let (f, rep) = configs(b);
    let rules = rules(b)?;
    let spam_rules = spam::Rules::compile(
        spam::Settings {
            community: community(b),
            policy_revision: 1,
            min_families: 2,
            link_threshold: None,
            word_splitter: false,
        },
        &[],
    )
    .map_err(|_| Problem::Coverage)?;
    for (id, now) in [(1, 100), (2, 120), (3, 121), (4, 122)] {
        let b = binding(now);
        let mut m = msg(id, now, "a new long book translation");
        m["entities"] =
            json!([{"type":"text_link","offset":0,"length":1,"url":"https://deny.example/"}]);
        let d = decode_value(b, id as u64, json!({"message":m}))?;
        let r = revision(b, &d, 1)?;
        let mut c = evaluation(b, &d, r);
        c.policy.modes.flood = Mode::Automatic;
        c.policy.modes.repetition = Mode::Automatic;
        c.policy.modes.spam = Mode::Automatic;
        c.flood = Some(f);
        c.repeat = Some(rep);
        c.filters = Some(&rules);
        c.spam = Some(&spam_rules);
        let proposal = processor.evaluate(&d, r, c)?;
        if id == 1 {
            assert_eq!(proposal.result.decision.disposition, Disposition::Review);
        }
        if id == 4 {
            assert!(proposal.result.incomplete.is_empty());
            for reason in [
                Reason::RateExceeded,
                Reason::RepeatedContent,
                Reason::SpamPattern,
                Reason::ProhibitedLink,
            ] {
                assert_eq!(
                    proposal
                        .result
                        .decision
                        .findings
                        .iter()
                        .filter(|x| x.reason == reason)
                        .count(),
                    1
                );
            }
            assert_eq!(proposal.result.decision.disposition, Disposition::Review);
        }
    }
    Ok(())
}

#[test]
fn invalidation_restarts_warmup_and_missing_required_newcomer_is_review() -> Result<(), Problem> {
    let b = binding(100);
    let mut processor = processor(b)?;
    let rules = rules(b)?;
    let (f, _) = configs(b);
    for (id, now) in [(1, 100), (2, 120), (3, 121)] {
        let b = binding(now);
        let d = decode_value(b, id as u64, json!({"message":link_msg(id,now)}))?;
        let r = revision(b, &d, 1)?;
        let mut c = evaluation(b, &d, r);
        c.policy.modes.flood = Mode::Automatic;
        c.flood = Some(f);
        c.filters = Some(&rules);
        if id == 3 {
            processor.invalidate();
        }
        let p = processor.evaluate(&d, r, c)?;
        if id == 2 {
            assert_eq!(p.result.decision.disposition, Disposition::DeleteCandidate);
        } else {
            assert!(p.result.incomplete.contains(&Check::Flood));
        }
    }
    let d = decode_value(b, 5, json!({"message":link_msg(1,100)}))?;
    let r = revision(b, &d, 1)?;
    let p = Processor::new(
        b.partition,
        flood::Limits {
            communities: 1,
            events_per_community: 64,
            album_members: 4,
        },
        repeat::Limits {
            communities: 1,
            records_per_chat: 32,
        },
    )?
    .evaluate(
        &d,
        r,
        Evaluation {
            filters: Some(&rules),
            newcomer_links_required: true,
            ..evaluation(b, &d, r)
        },
    )?;
    assert_eq!(p.result.decision.disposition, Disposition::Review);
    assert!(p.result.incomplete.contains(&Check::NewcomerLinks));
    Ok(())
}

#[test]
fn actual_scam_receives_visible_and_hidden_targets_from_same_utf16_span() -> Result<(), Problem> {
    let b = binding(100);
    let mut m = msg(1, 100, "https://official.example/");
    m["entities"] =
        json!([{"type":"text_link","offset":0,"length":25,"url":"https://deny.example/"}]);
    let d = decode_value(b, 5, json!({"message":m}))?;
    let r = revision(b, &d, 1)?;
    let rules = scam::Rules::compile(community(b), 1, &[], &[]).map_err(|_| Problem::Coverage)?;
    let mut c = evaluation(b, &d, r);
    c.policy.modes.link_word = Mode::Off;
    c.policy.modes.scam = Mode::Automatic;
    c.scam = Some(&rules);
    let p = processor(b)?.evaluate(&d, r, c)?;
    assert_eq!(p.result.decision.disposition, Disposition::Review);
    assert!(p
        .result
        .decision
        .findings
        .iter()
        .any(|f| f.reason == Reason::ScamIndicator));
    Ok(())
}
