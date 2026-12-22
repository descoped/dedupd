import DedupdClient
import Foundation

/// The rules and the words of agreeing to a model the safety check forbids.
/// The daemon decides what is forbidden and checks the signature; what the
/// two sheets ask of the owner, and when their buttons work, is here, so the
/// views only draw it and a test can run it.
enum ConsentRules {
    /// How long a sheet's button stays off after the sheet opens, so that
    /// keys pressed in a row by habit are over before it can be used.
    static let wait: Duration = .seconds(5)

    /// The name the owner must type: the model's, exactly. Spaces around it
    /// are not part of it.
    static func nameMatches(_ typed: String, model: String) -> Bool {
        typed.trimmingCharacters(in: .whitespacesAndNewlines) == model
    }

    /// The first sheet's button works when the box is ticked and the wait is over.
    static func canContinue(ticked: Bool, waited: Bool) -> Bool {
        ticked && waited
    }

    /// The sentence the owner types in the second sheet, besides the name.
    static let phrase = "I accept the risk of contaminating this Mac"

    /// The second sheet's button works when the name and the sentence are
    /// typed exactly and the wait is over.
    static func canConfirm(typed: String, phrase: String, model: String, waited: Bool) -> Bool {
        waited && nameMatches(typed, model: model)
            && phrase.trimmingCharacters(in: .whitespacesAndNewlines) == Self.phrase
    }
}

/// The words go by what the job was asked as (`asked`), which is what the
/// owner's signature stands for. Where the job is listed (`kind`) is another
/// thing: an activation that has files to download is listed as a download.
extension Job {
    private var agreesToActivation: Bool { asked == .activation }

    /// What the button is called, by what the job is for.
    var anywayTitle: String {
        agreesToActivation ? "Activate Anyway…" : "Download Anyway…"
    }

    /// What the owner agrees to, in a sentence, by what the job is for.
    func consentEffect(_ sources: ModelSources) -> String {
        if agreesToActivation {
            let names = apps.map(sources.inSentence).joined(separator: ", ")
            let into = names.isEmpty ? "the apps you chose" : names
            return isActivation
                ? "If you go on, dedupd puts this model into \(into). Downloading it was a separate step, and this is another one."
                : "If you go on, dedupd downloads the files it does not have and puts this model into \(into)."
        }
        return "If you go on, dedupd downloads this model and stores it. It is put into no app. "
            + "Activating it later is a separate step with its own confirmation."
    }

    /// What the button does, for its help text.
    var anywayHelp: String {
        "\(agreesToActivation ? "Activate" : "Download") anyway: agree, with your login password, "
            + "to use this model although it was flagged as dangerous"
    }

    /// Whether `request` asks for a signature of what the app has shown: the
    /// same action, job, model and commit, also in the text that is signed.
    func isWhat(_ request: ConsentRequest) -> Bool {
        let action = agreesToActivation ? "activation" : "download"
        let signed = request.message.split(separator: "\n", omittingEmptySubsequences: false).prefix(5).map(String.init)
        return request.action == action && request.repo == repo && request.commit == commit
            && signed == ["dedupd-override-v1", action, String(id), repo, request.commit]
    }
}

/// What the system's authentication dialog says.
func consentReason(for job: Job) -> String {
    "\(job.asked == .activation ? "activate" : "download") \(job.repo), which was flagged as dangerous"
}
