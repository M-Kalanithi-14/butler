//! Signed reviews of commits and milestones (SPEC §6.4, M10).
use super::*;
use sign::{check, fingerprint, unsigned_review_id};

#[derive(Debug, Serialize)]
pub struct ReviewInfo {
    pub id: String,
    pub reviewer: String,
    pub verdict: String,
    pub message: String,
    pub subject: String,
    pub time: i64,
    pub signer: Option<String>,
    pub valid: bool,
}

fn verdict_text(v: Verdict) -> &'static str {
    match v {
        Verdict::Requested => "review requested",
        Verdict::Approved => "approved",
        Verdict::ChangesRequested => "changes requested",
        Verdict::Comment => "comment",
    }
}

impl Repo {
    /// The commit a revision or milestone name stands for.
    pub fn resolve_commit(&self, rev: &str) -> Result<ObjectId> {
        self.peel(self.resolve(rev)?)
    }

    /// Write a signed review of `rev` (a milestone name or any revision).
    pub fn review_add(
        &self,
        rev: &str,
        verdict: Verdict,
        message: &str,
        path: Option<&str>,
        locator: Option<&str>,
    ) -> Result<ReviewInfo> {
        let target = self.peel(self.resolve(rev)?)?;
        let now = jiff::Timestamp::now().as_second();
        let mut r = Review {
            v: 1,
            target,
            reviewer: Person {
                name: self.config.user.name.clone(),
                email: self.config.user.email.clone(),
            },
            time: now,
            verdict,
            message: message.to_string(),
            subject: rev.to_string(),
            comments: if message.is_empty() {
                vec![]
            } else {
                vec![ReviewComment {
                    path: path.map(String::from),
                    locator: locator.map(String::from),
                    text: message.to_string(),
                }]
            },
            sig: None,
            extra: BTreeMap::new(),
        };
        r.sig = Some(Self::require_sig(&unsigned_review_id(&r)?)?);
        let (id, _) = self.write(TAG_REVIEW, &r)?;
        let _l = self.store.lock()?;
        self.store.update_ref(
            &format!("refs/reviews/{}", id.to_hex()),
            None,
            id,
            &self.config.user.name,
            "review",
        )?;
        drop(_l);
        self.audit(
            "review",
            json!({"review": id.to_hex(), "commit": target.to_hex(), "verdict": verdict_text(verdict), "subject": rev}),
        )?;
        Ok(self.review_info(&id, &r))
    }

    /// Reviews in this repository (pulled ones included), oldest first; of one commit when given.
    pub fn reviews_of(&self, target: Option<&ObjectId>) -> Result<Vec<(ObjectId, Review)>> {
        let mut v = vec![];
        for r in self.store.list_refs("refs/reviews")? {
            if let Some(id) = self.store.read_ref(&r)? {
                let rv: Review = self.read(TAG_REVIEW, &id)?;
                if target.is_none_or(|t| *t == rv.target) {
                    v.push((id, rv));
                }
            }
        }
        v.sort_by_key(|a| (a.1.time, a.0.to_hex()));
        Ok(v)
    }

    pub fn review_info(&self, id: &ObjectId, r: &Review) -> ReviewInfo {
        let valid = match (&r.sig, unsigned_review_id(r)) {
            (Some(s), Ok(u)) => check(s, &u),
            _ => false,
        };
        ReviewInfo {
            id: id.to_hex(),
            reviewer: r.reviewer.name.clone(),
            verdict: verdict_text(r.verdict).into(),
            message: r.message.clone(),
            subject: r.subject.clone(),
            time: r.time,
            signer: r.sig.as_ref().map(|s| fingerprint(&s.key)),
            valid,
        }
    }

    /// One short text per reviewed commit, for `log`: "approved by A; changes requested by B".
    pub fn review_marks(&self) -> Result<HashMap<ObjectId, String>> {
        let mut parts: HashMap<ObjectId, Vec<String>> = HashMap::new();
        for (id, r) in self.reviews_of(None)? {
            if r.verdict == Verdict::Comment {
                continue;
            }
            let i = self.review_info(&id, &r);
            let t = if i.valid {
                format!("{} by {}", i.verdict, i.reviewer)
            } else {
                format!("INVALID signature on review by {}", i.reviewer)
            };
            parts.entry(r.target).or_default().push(t);
        }
        Ok(parts.into_iter().map(|(k, v)| (k, v.join("; "))).collect())
    }
}
