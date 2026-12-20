import DedupdClient
import SwiftUI

/// What the safety check looked at and found, before the download and again
/// after it: the daemon's record of each look, and the findings in words.
struct SafetySection: View {
    let job: Job

    var body: some View {
        if job.checkedBefore != nil || job.checkedAfter != nil || !job.findings.isEmpty {
            InspectorSection(title: "Safety check") {
                VStack(alignment: .leading, spacing: 8) {
                    if let before = job.checkedBefore {
                        look(before, .before)
                    }
                    if let after = job.checkedAfter {
                        look(after, .after)
                    } else if job.checkedBefore != nil, job.state == .done {
                        Text("The look after the download was not recorded.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    ForEach(Array(job.findings.enumerated()), id: \.offset) { _, finding in
                        Label {
                            Text(verbatim: finding.words)
                        } icon: {
                            Image(systemName: finding.symbol).foregroundStyle(finding.tint)
                        }
                        .font(.callout)
                    }
                }
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("safety-section")
            }
        }
    }

    private func look(_ check: SafetyCheck, _ stage: CheckStage) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: check.headline(stage))
                .font(.callout.weight(.medium))
            ForEach(check.asked(stage), id: \.self) { line in
                Text(verbatim: line)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }
}
