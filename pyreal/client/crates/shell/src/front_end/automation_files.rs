//! The Import Settings and Export Settings windows between Horizon and the plugin host: the
//! host's views drawn, and the windows' requests carried to the host's desk.

use pyreal_horizon::ui::panels::automation::files::{
    ExportPage, ExportPart, FilesRequest, FilesView, ImportPage, ImportReport,
};
use pyreal_horizon::ui::panels::automation::Chip;
use pyreal_plugin_host::automation::files::bundle::Part;
use pyreal_plugin_host::automation::files::desk::{ExportView, FilesAsk, ImportView};
use pyreal_plugin_host::automation::files::export::ExportKind;
use pyreal_plugin_host::automation::files::import::RuleChip;

/// The kinds of export, in the order the window lists them.
pub(crate) const KINDS: [ExportKind; 2] = [ExportKind::Usd, ExportKind::Pyreal];

/// A rule's chip as the window draws it.
pub(crate) const fn chip_of(c: RuleChip) -> Chip {
    match c {
        RuleChip::Allowed => Chip::Allowed,
        RuleChip::AtTheKeyboard => Chip::AtTheKeyboard,
        RuleChip::NotAllowed => Chip::NotAllowed,
        RuleChip::Unknown => Chip::Unknown,
    }
}

/// The import window's page from the host's view.
pub(crate) fn import_page(v: ImportView) -> ImportPage {
    ImportPage {
        files: v.files,
        picked: v.picked,
        into: v.into,
        report: v.report.map(|r| ImportReport {
            kind: r.kind,
            rows: r.rows,
            left_out: r.left_out.into_iter().map(|l| (l.name, l.why)).collect(),
            not_in_world: r.not_in_world,
            rules: r
                .rules
                .into_iter()
                .map(|(_, l, c)| (l, chip_of(c)))
                .collect(),
        }),
        line: v.line,
        undo: v.undo,
        folder: v.folder,
    }
}

/// The export window's page from the host's view.
pub(crate) fn export_page(v: ExportView, kept: Option<std::path::PathBuf>) -> ExportPage {
    ExportPage {
        from: v.from,
        kinds: KINDS.iter().map(|k| k.words().to_owned()).collect(),
        kind: KINDS.iter().position(|k| *k == v.kind).unwrap_or(0),
        ticks: v.kind == ExportKind::Pyreal,
        name: v.name,
        parts: v
            .rows
            .into_iter()
            .map(|r| ExportPart {
                part: Part::ALL
                    .iter()
                    .position(|p| *p == r.part)
                    .and_then(|i| u8::try_from(i).ok())
                    .unwrap_or(0),
                label: r.label,
                count: r.count,
                ticked: r.ticked,
            })
            .collect(),
        left_out: v.left_out,
        never: v.never,
        line: v.line,
        folder: v.folder,
        kept,
    }
}

/// A window's request as the host's desk takes it; none for a folder shown, which is the
/// shell's own.
pub(crate) fn ask_of(r: &FilesRequest) -> Option<FilesAsk> {
    Some(match r {
        FilesRequest::Pick(f) => FilesAsk::Pick(f.clone()),
        FilesRequest::Import => FilesAsk::Import,
        FilesRequest::Undo => FilesAsk::Undo,
        FilesRequest::Cancel => FilesAsk::Cancel,
        FilesRequest::Kind(i) => FilesAsk::Kind(KINDS.get(*i).copied().unwrap_or_default()),
        FilesRequest::Tick(p, on) => FilesAsk::Tick(*Part::ALL.get(usize::from(*p))?, *on),
        FilesRequest::Name(n) => FilesAsk::Name(n.clone()),
        FilesRequest::Export => FilesAsk::Export,
        FilesRequest::ShowFolder(_) => return None,
    })
}

/// Carry the windows' requests to the host, showing a folder asked for.
pub(crate) fn carry(host: &mut pyreal_plugin_host::PluginHost, requests: Vec<FilesRequest>) {
    for r in requests {
        match ask_of(&r) {
            Some(a) => host.files_ask(a),
            None => {
                if let FilesRequest::ShowFolder(dir) = r {
                    pyreal_client_runtime::hitch::open_folder(&dir);
                }
            }
        }
    }
}

/// The windows' view from the host, for those open.
pub(crate) fn view(
    host: &mut pyreal_plugin_host::PluginHost,
    import: bool,
    export: bool,
) -> FilesView {
    let kept = host.automation_folder().map(|d| d.join("automation"));
    FilesView {
        import: if import {
            import_page(host.import_view())
        } else {
            ImportPage::default()
        },
        export: if export {
            export_page(host.export_view(), kept)
        } else {
            ExportPage::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_window_request_reaches_the_hosts_desk_as_its_own() {
        assert_eq!(
            ask_of(&FilesRequest::Pick("a.usd".into())),
            Some(FilesAsk::Pick("a.usd".into()))
        );
        assert_eq!(ask_of(&FilesRequest::Import), Some(FilesAsk::Import));
        assert_eq!(ask_of(&FilesRequest::Undo), Some(FilesAsk::Undo));
        assert_eq!(ask_of(&FilesRequest::Cancel), Some(FilesAsk::Cancel));
        assert_eq!(
            ask_of(&FilesRequest::Kind(1)),
            Some(FilesAsk::Kind(ExportKind::Pyreal))
        );
        assert_eq!(
            ask_of(&FilesRequest::Kind(9)),
            Some(FilesAsk::Kind(ExportKind::Usd))
        );
        assert_eq!(
            ask_of(&FilesRequest::Tick(7, false)),
            Some(FilesAsk::Tick(Part::Shop, false))
        );
        assert_eq!(ask_of(&FilesRequest::Tick(200, true)), None);
        assert_eq!(
            ask_of(&FilesRequest::Name("x".into())),
            Some(FilesAsk::Name("x".into()))
        );
        assert_eq!(ask_of(&FilesRequest::Export), Some(FilesAsk::Export));
        assert_eq!(ask_of(&FilesRequest::ShowFolder("/x".into())), None);
        for (i, p) in Part::ALL.iter().enumerate() {
            let n = u8::try_from(i).unwrap_or(0);
            assert_eq!(
                ask_of(&FilesRequest::Tick(n, true)),
                Some(FilesAsk::Tick(*p, true))
            );
        }
    }

    #[test]
    fn the_hosts_report_reaches_the_window_with_its_chips() {
        use pyreal_plugin_host::automation::files::bundle::LeftOut;
        use pyreal_plugin_host::automation::files::import::Report;
        let v = ImportView {
            files: vec!["a.usd".into()],
            picked: Some("a.usd".into()),
            report: Some(Report {
                kind: "A Virindi Tank settings profile".into(),
                rows: vec![("Monster rules".into(), "4".into())],
                left_out: vec![LeftOut {
                    name: "SplitPeas".into(),
                    why: "Pyreal has no setting for this yet".into(),
                }],
                rules: vec![(
                    pyreal_plugin_api::BotFeature::Combat,
                    "line".into(),
                    RuleChip::NotAllowed,
                )],
                ..Report::default()
            }),
            into: Some("Mira on Thistledown".into()),
            ..ImportView::default()
        };
        let p = import_page(v);
        let r = p.report.expect("report");
        assert_eq!(r.rules, [("line".to_owned(), Chip::NotAllowed)]);
        assert_eq!(r.left_out[0].0, "SplitPeas");
        assert_eq!(p.into.as_deref(), Some("Mira on Thistledown"));
    }
}
