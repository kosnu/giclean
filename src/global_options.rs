//! Parse only the prefix before the subcommand, keeping flag-shaped values intact.
use std::ffi::OsString;

pub fn prepare(
    args: Vec<OsString>,
) -> Result<
    (
        Vec<OsString>,
        Option<crate::audit::Audit>,
        crate::worktrees::IgnoredPolicy,
    ),
    String,
> {
    let mut config = None;
    let mut audit = None;
    let mut snapshot = None;
    let mut skip_config = false;
    let mut iter = args.into_iter().peekable();
    while let Some(flag) = iter.peek().and_then(|a| a.to_str()) {
        if flag == "--no-config" {
            if skip_config || config.is_some() {
                return Err("specify --config or --no-config only once".into());
            }
            skip_config = true;
            iter.next();
            continue;
        }
        if flag == "--config" && skip_config {
            return Err("specify --config or --no-config only once".into());
        }
        let slot = match flag {
            "--config" => &mut config,
            "--audit-log" => &mut audit,
            "--batch-ignored-policy" => &mut snapshot,
            _ => break,
        };
        let flag = iter.next().unwrap();
        if slot.is_some() {
            return Err(format!("specify {} only once", flag.to_string_lossy()));
        }
        *slot = Some(
            iter.next()
                .filter(|a| !a.is_empty())
                .ok_or("global option requires a file path")?,
        );
    }
    let mut args: Vec<_> = iter.collect();
    // Normalize only the command position, before defaults and audit classify it.
    // Keep the internal command ID stable for existing audit consumers.
    if args.first().is_some_and(|a| a == "wt-prune") {
        eprintln!("giclean: wt-prune is deprecated; use `giclean wt prune` instead.");
    } else if args.first().is_some_and(|a| a == "wt") && args.get(1).is_some_and(|a| a == "prune") {
        args.remove(1);
        args[0] = "wt-prune".into();
    }
    let (mut args, mut policy) = crate::config::resolve(args, config, skip_config)?;
    if let Some(snapshot) = snapshot {
        if !skip_config || args.first().is_none_or(|arg| arg != "wt") {
            return Err("batch ignored policy requires --no-config wt".into());
        }
        policy = crate::worktrees::IgnoredPolicy::parse_snapshot(
            snapshot.to_str().ok_or("invalid ignored policy snapshot")?,
        )?;
    }
    if let Some(path) = audit {
        args.splice(0..0, [OsString::from("--audit-log"), path]);
    }
    // No mutation has run. A failed audit setup still aborts before dispatch.
    let (args, audit) = crate::audit::prepare(args)?;
    Ok((args, audit, policy))
}
