//! F51: separate existing referrals from public campaign identifiers.
//! No signup mutation, token issuance, tracking, redirects or I/O.

use crate::{book_card::PublicOrigin, community::Scope};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    Invalid,
    Unauthorized,
    Stale,
    WrongScope,
    Unavailable,
    Duplicate,
    Revoked,
}

fn fresh(observed_at: u64, valid_until: u64, now: u64) -> bool {
    observed_at <= now && now < valid_until
}

fn valid_scope(scope: Scope) -> bool {
    scope.environment > 0 && scope.bot_id > 0 && scope.chat_id < 0
}

fn valid_code(code: &str) -> bool {
    (6..=64).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn valid_alias(alias: &str) -> bool {
    (3..=64).contains(&alias.len())
        && !["admin", "api", "auth", "books", "login", "mail", "me"].contains(&alias)
        && alias.bytes().enumerate().all(|(index, b)| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || (index > 0 && b == b'-')
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AliasPrefix {
    Go,
    Promo,
}

pub enum ReferralLink<'a> {
    Registration,
    Alias { prefix: AliasPrefix, alias: &'a str },
    Book(u64),
}

/// Authoritative existing TOR reader referral, never a campaign alias.
pub struct ReferralProof<'a> {
    pub owner_id: i64,
    pub actor_id: i64,
    pub code: &'a str,
    pub active_default_reader_code: bool,
    pub session_authorized: bool,
    pub resolved_alias: Option<(AliasPrefix, &'a str)>,
    pub public_book_id: Option<u64>,
    pub observed_at: u64,
    pub valid_until: u64,
}

pub fn own_referral_url(
    origin: &PublicOrigin,
    proof: &ReferralProof<'_>,
    target: ReferralLink<'_>,
    now: u64,
) -> Result<String, Denial> {
    if proof.owner_id <= 0 || !valid_code(proof.code) {
        return Err(Denial::Invalid);
    }
    if proof.actor_id != proof.owner_id
        || !proof.session_authorized
        || !proof.active_default_reader_code
    {
        return Err(Denial::Unauthorized);
    }
    if !fresh(proof.observed_at, proof.valid_until, now) {
        return Err(Denial::Stale);
    }
    match target {
        ReferralLink::Registration => Ok(format!("{}/r/{}", origin.origin(), proof.code)),
        ReferralLink::Alias { prefix, alias } => {
            if !valid_alias(alias) || proof.resolved_alias != Some((prefix, alias)) {
                return Err(Denial::Invalid);
            }
            let prefix = match prefix {
                AliasPrefix::Go => "go",
                AliasPrefix::Promo => "promo",
            };
            Ok(format!("{}/{prefix}/{alias}", origin.origin()))
        }
        ReferralLink::Book(id) if id > 0 && proof.public_book_id == Some(id) => {
            Ok(format!("{}?ref={}", origin.book_url(id), proof.code))
        }
        ReferralLink::Book(_) => Err(Denial::Unavailable),
    }
}

/// Public, nonsecret, server-issued identifier. The adapter must allocate
/// a random unique ID; this parser does not mint one or authorize access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CampaignId([u8; 26]);

impl CampaignId {
    pub fn parse(raw: &str) -> Option<Self> {
        let bytes: [u8; 26] = raw.strip_prefix("pc_")?.as_bytes().try_into().ok()?;
        bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || matches!(b, b'2'..=b'7'))
            .then_some(Self(bytes))
    }

    pub fn public_value(self) -> String {
        format!("pc_{}", String::from_utf8_lossy(&self.0))
    }
}

/// Canonical Telegram username, not an invite, arbitrary URL or raw chat ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicUsername(String);

impl PublicUsername {
    pub fn parse(raw: &str) -> Option<Self> {
        if !(5..=32).contains(&raw.len())
            || !raw.as_bytes()[0].is_ascii_alphabetic()
            || !raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return None;
        }
        let name = raw.to_ascii_lowercase();
        if [
            "joinchat",
            "addstickers",
            "proxy",
            "socks",
            "share",
            "iv",
            "login",
            "confirmphone",
            "setlanguage",
            "addtheme",
            "addlist",
            "boost",
            "invoice",
            "giftcode",
            "contact",
            "addemoji",
            "nft",
            "passport",
            "resolve",
            "privatepost",
            "msg",
            "web",
            "c",
            "settings",
            "telegram",
            "login",
            "premium",
            "business",
            "stars",
        ]
        .contains(&name.as_str())
        {
            return None;
        }
        Some(Self(name))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    pub fn url(&self) -> String {
        format!("https://t.me/{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Book(u64),
    Collection(u64),
    Telegram(Scope),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    IntoTor,
    OutToTelegram,
}

impl Target {
    pub fn direction(self) -> Direction {
        match self {
            Self::Book(_) | Self::Collection(_) => Direction::IntoTor,
            Self::Telegram(_) => Direction::OutToTelegram,
        }
    }
}

/// Exact destination lookup. For Telegram, verified means a current public
/// approved username resolving to the numeric scope, not an invite hash.
pub struct TargetProof<'a> {
    pub target: Target,
    pub public_verified: bool,
    pub approved: bool,
    pub username: Option<&'a PublicUsername>,
    pub observed_at: u64,
    pub valid_until: u64,
}

fn destination(
    origin: &PublicOrigin,
    target: Target,
    proof: &TargetProof<'_>,
    now: u64,
) -> Result<String, Denial> {
    if target != proof.target {
        return Err(Denial::WrongScope);
    }
    if !fresh(proof.observed_at, proof.valid_until, now) {
        return Err(Denial::Stale);
    }
    if !proof.public_verified || !proof.approved {
        return Err(Denial::Unavailable);
    }
    match target {
        Target::Book(id) if id > 0 && proof.username.is_none() => Ok(origin.book_url(id)),
        Target::Collection(id) if id > 0 && proof.username.is_none() => {
            Ok(origin.collection_url(id))
        }
        Target::Telegram(scope) if valid_scope(scope) => proof
            .username
            .map(PublicUsername::url)
            .ok_or(Denial::Unavailable),
        _ => Err(Denial::Invalid),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Campaign {
    pub id: CampaignId,
    pub source: Scope,
    pub owner_id: i64,
    pub placement_id: u64,
    pub revision: u64,
    pub target: Target,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IssueProof {
    pub campaign: Campaign,
    pub actor_id: i64,
    pub community_revision: u64,
    pub session_authorized: bool,
    pub can_issue: bool,
    pub confirmed: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

fn check_campaign(campaign: Campaign) -> Result<(), Denial> {
    if !valid_scope(campaign.source)
        || campaign.owner_id <= 0
        || campaign.placement_id == 0
        || campaign.revision == 0
    {
        return Err(Denial::Invalid);
    }
    if let Target::Telegram(target) = campaign.target {
        if target != campaign.source {
            return Err(Denial::WrongScope);
        }
    }
    Ok(())
}

/// Proposal for a TOR transaction, not a live link. No campaign landing
/// route is assumed to exist. Public value contains only the opaque ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuePlan {
    pub campaign: Campaign,
    pub expected_community_revision: u64,
    pub destination_url: String,
}

pub fn plan_issue(
    origin: &PublicOrigin,
    campaign: Campaign,
    proof: IssueProof,
    target: &TargetProof<'_>,
    existing: Option<Campaign>,
    now: u64,
) -> Result<IssuePlan, Denial> {
    check_campaign(campaign)?;
    if campaign != proof.campaign {
        return Err(Denial::WrongScope);
    }
    if !fresh(proof.observed_at, proof.valid_until, now) {
        return Err(Denial::Stale);
    }
    if !campaign.active
        || proof.community_revision == 0
        || proof.actor_id <= 0
        || proof.actor_id != campaign.owner_id
        || !proof.session_authorized
        || !proof.can_issue
        || !proof.confirmed
    {
        return Err(Denial::Unauthorized);
    }
    // A collision or repeated issue never overwrites an existing source.
    if existing.is_some() {
        return Err(Denial::Duplicate);
    }
    Ok(IssuePlan {
        campaign,
        expected_community_revision: proof.community_revision,
        destination_url: destination(origin, campaign.target, target, now)?,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolveProof {
    pub campaign: Campaign,
    pub source_current: bool,
    pub observed_at: u64,
    pub valid_until: u64,
}

/// Resolve a current issued ID to an allowlisted destination. This proves
/// neither a human click nor a signup. A revoked campaign never redirects
/// to Telegram; authorized canonical TOR pages remain accessible directly.
pub fn resolve_campaign(
    origin: &PublicOrigin,
    id: CampaignId,
    proof: ResolveProof,
    target: &TargetProof<'_>,
    now: u64,
) -> Result<String, Denial> {
    let campaign = proof.campaign;
    check_campaign(campaign)?;
    if id != campaign.id {
        return Err(Denial::WrongScope);
    }
    if !fresh(proof.observed_at, proof.valid_until, now) {
        return Err(Denial::Stale);
    }
    if !campaign.active || !proof.source_current {
        return Err(Denial::Revoked);
    }
    destination(origin, campaign.target, target, now)
}
