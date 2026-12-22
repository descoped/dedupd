//! The sentences for findings. They are for people and for the log; the app
//! words findings itself from their typed values, and nothing reads a
//! reason back out of these.

use super::{Finding, Kind};

/// One finding as a sentence.
pub fn sentence(f: &Finding) -> String {
    let file = &f.file;
    let n = f.amount;
    match f.kind {
        Kind::BytesAfterTensors => {
            format!("{file} has {n} bytes after its last tensor, which no loader reads")
        }
        Kind::BytesBetweenTensors => {
            format!("{file} has {n} bytes between its tensors that belong to none of them")
        }
        Kind::NotTheFormatItIsNamedAs => format!("{file} is not in the format its name says"),
        Kind::UnknownTensorType => format!(
            "{file} uses a tensor type (number {n}) this version does not know, so its layout was not checked"
        ),
        Kind::EndsInsideTheTensors => {
            format!("{file} is {n} bytes shorter than its tensors need")
        }
        Kind::HeaderNotUnderstood => {
            format!("{file} has a header that could not be read to the end")
        }
        Kind::ExecutableFile => format!("{file} is a program, which no model needs"),
        Kind::CodeFile => format!("{file} is code that a loader may run"),
        Kind::PickleWeights => format!("{file} loads by running code (pickle)"),
        Kind::ArchiveFile => format!("{file} is an archive, with files nobody has listed"),
        Kind::TemplateCommand => {
            format!("The chat template in {file} names a command to run")
        }
        Kind::TemplateCodeAccess => {
            format!("The chat template in {file} reaches into the template engine's objects")
        }
        Kind::TemplateInstruction => {
            format!(
                "The chat template in {file} gives the model an order that is not about the conversation"
            )
        }
        Kind::TemplateUrl => format!("The chat template in {file} holds a web address"),
        Kind::TemplateEncoded => {
            format!("The chat template in {file} holds a long run of encoded data")
        }
        Kind::TemplateNotRead => {
            format!("The chat template in {file} could not be read, so it was not checked")
        }
        Kind::KnownMalware => {
            let name = &f.name;
            format!("The virus scanner on this Mac knows {file} as malware ({name})")
        }
        Kind::ScanSkipped => {
            format!(
                "{file} ({n} bytes) was not scanned in full: it goes past a limit of the virus scanner"
            )
        }
        Kind::ScanFailed => {
            format!("{file} was not scanned: the virus scanner gave no answer")
        }
        Kind::HubMalware => {
            format!("Hugging Face's own scan lists {file} as holding a virus")
        }
        Kind::HubUnsafe => format!("Hugging Face's own scan lists {file} as unsafe"),
        Kind::HubFlagged => {
            format!("Hugging Face lists {file} among its files with issues")
        }
    }
}

/// Why a model was not downloaded, for the job's detail line.
pub fn stopped(findings: &[Finding]) -> String {
    let Some(first) = findings
        .iter()
        .find(|f| f.level == super::Level::Forbidden)
        .or(findings.first())
    else {
        return "Not downloaded.".to_string();
    };
    // Only other findings that would stop the model count: a caution is not "more" of the problem.
    let more = findings
        .iter()
        .filter(|f| f.level == super::Level::Forbidden && !std::ptr::eq(*f, first))
        .count();
    let tail = match more {
        0 => String::new(),
        n => format!(" (and {n} more)"),
    };
    if first.kind == Kind::KnownMalware {
        // Found in what was downloaded: kept in the store, put into no app.
        return format!(
            "Not activated: {}{tail}. The file is in the store and in no app. dedupd does not activate a model with a problem like this unless you choose to, in the app.",
            sentence(first)
        );
    }
    format!(
        "Not downloaded: {}{tail}. dedupd does not download a model with a problem like this unless you choose to, in the app.",
        sentence(first)
    )
}

/// What the job says while a safety check runs: which look it is, and what
/// it covers. `scanning`: the virus scanner is set up and takes part in the
/// look after the download.
pub fn checking(after_download: bool, scanning: bool) -> String {
    match (after_download, scanning) {
        (false, _) => "Looking at the file names, the layout of the files and the chat templates before the download".into(),
        (true, true) => "Checking the stored files: their layout and, with the virus scanner, the files that can hold code".into(),
        (true, false) => "Looking at the stored files again".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::Level;

    fn f(level: Level, kind: Kind, file: &str, amount: u64) -> Finding {
        Finding {
            name: String::new(),
            level,
            kind,
            file: file.into(),
            amount,
        }
    }

    #[test]
    fn the_stop_names_the_forbidden_finding_first() {
        let list = [
            f(Level::Caution, Kind::CodeFile, "a.py", 0),
            f(Level::Forbidden, Kind::BytesAfterTensors, "m.gguf", 9),
        ];
        let text = stopped(&list);
        assert!(
            text.starts_with("Not downloaded: m.gguf has 9 bytes"),
            "{text}"
        );
        assert!(
            !text.contains("more"),
            "a caution is not another reason to stop: {text}"
        );
    }

    #[test]
    fn the_stop_counts_only_the_other_forbidden_findings() {
        let list = [
            f(Level::Forbidden, Kind::KnownMalware, "eicar.py", 0),
            f(Level::Caution, Kind::CodeFile, "eicar.py", 0),
            f(Level::Forbidden, Kind::BytesAfterTensors, "m.gguf", 9),
        ];
        let text = stopped(&list);
        assert!(text.contains("(and 1 more)"), "{text}");
        assert!(text.starts_with("Not activated:"), "{text}");
    }

    #[test]
    fn every_kind_has_a_sentence_that_names_its_file() {
        for kind in [
            Kind::BytesAfterTensors,
            Kind::BytesBetweenTensors,
            Kind::NotTheFormatItIsNamedAs,
            Kind::UnknownTensorType,
            Kind::EndsInsideTheTensors,
            Kind::HeaderNotUnderstood,
            Kind::ExecutableFile,
            Kind::CodeFile,
            Kind::PickleWeights,
            Kind::ArchiveFile,
        ] {
            assert!(sentence(&f(Level::Caution, kind, "x/y", 1)).starts_with("x/y "));
        }
    }
}
