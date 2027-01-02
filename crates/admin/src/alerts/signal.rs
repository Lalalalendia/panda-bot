use super::{Error, Report};

macro_rules! signals {
    ($($signal:ident => $kind:ident.$field:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum Signal {
            $($signal),+
        }

        impl Signal {
            pub const ALL: &'static [Self] = &[$(Self::$signal),+];

            pub(super) fn read(self, report: &Report) -> Result<(&'static str, Option<u64>), Error> {
                match (self, report) {
                    $((Self::$signal, Report::$kind { $field, .. }) => {
                        Ok((report.label(stringify!($field))?, *$field))
                    }),+,
                    _ => Err(Error::Mismatch),
                }
            }
        }
    };
}

signals! {
    OverdueBooks => Overdue.books,
    OverdueReports => Overdue.reports,
    OverdueTickets => Overdue.tickets,
    AnomaliesSignups => Anomalies.signups,
    AnomaliesActivity => Anomalies.activity,
    SecurityAutomated => Security.automated,
    SecurityBlocked => Security.blocked,
    BansAdded => Bans.added,
    BansRepeat => Bans.repeat,
    VpsCpu => Vps.cpu,
    VpsRam => Vps.ram,
    VpsSwap => Vps.swap,
    VpsDisk => Vps.disk,
    CiFailed => Ci.failed,
    DeploymentsFailed => Deployments.failed,
    DeploymentsRolledBack => Deployments.rolled_back,
    BackupsAgeHours => Backups.age_hours,
    BackupsFailed => Backups.failed,
    BackupsInvalid => Backups.invalid,
    ErrorsMissing => Errors.missing,
    ErrorsInternal => Errors.internal,
    ErrorsGateway => Errors.gateway,
    LatencyP95Ms => Latency.p95_ms,
    LatencyP99Ms => Latency.p99_ms,
    LatencySlow => Latency.slow,
    SeoErrors => Seo.errors,
    QueuesPending => Queues.pending,
    QueuesOldestMinutes => Queues.oldest_minutes,
    QueuesStalled => Queues.stalled,
    QueuesFailed => Queues.failed,
    DependenciesAuditFailures => Dependencies.audit_failures,
    DependenciesDenyFailures => Dependencies.deny_failures,
    DependenciesVulnerable => Dependencies.vulnerable,
    DependenciesCritical => Dependencies.critical,
    CertificatesExpired => Certificates.expired,
    CertificatesDaysLeft => Certificates.days_left,
}
