import DedupdClient
import SwiftUI

/// A model in all the editions dedupd holds: which apps have each, and
/// whether one of them would do.
struct FamilyInspector: View {
    let row: LibraryRow

    @Environment(LibraryStore.self) private var library
    @Environment(DaemonStore.self) private var daemon

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                VStack(alignment: .leading, spacing: 6) {
                    Text(verbatim: row.name)
                        .font(.title3.weight(.semibold))
                        .textSelection(.enabled)
                    Text(verbatim: "\(row.organisation) · \(ByteFormat.string(row.bytes))")
                        .foregroundStyle(.secondary)
                }
                if let detail = library.family.value {
                    content(detail)
                } else if let failure = library.family.failure {
                    FailureLabel(message: failure)
                } else {
                    ProgressView()
                        .frame(maxWidth: .infinity)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(16)
        }
        .accessibilityIdentifier("family-inspector")
    }

    @ViewBuilder
    private func content(_ detail: FamilyDetail) -> some View {
        InspectorSection(title: "Editions") {
            ForEach(detail.editions) { edition in
                EditionRow(edition: edition)
            }
            Text("Each edition is a download of its own and takes its own space. Select one to activate, archive or delete it.")
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        if let words = detail.overlapWords(daemon.sources), let overlap = detail.overlap {
            InspectorSection(title: "One edition is enough") {
                Text(verbatim: words)
                    .font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("overlap")
                ForEach(overlap.others, id: \.self) { repo in
                    HStack {
                        Text(verbatim: repo)
                            .font(.callout)
                            .lineLimit(1)
                            .truncationMode(.middle)
                        Spacer()
                        Button("Delete…", role: .destructive) {
                            Task { await library.planDelete(repo) }
                        }
                        .controlSize(.small)
                        .disabled(library.isMoving)
                        .help("Shows what would be deleted, and asks first")
                        .accessibilityIdentifier("delete-\(repo)")
                    }
                }
            }
        }
    }
}

/// One edition, which opens its own details.
private struct EditionRow: View {
    let edition: Edition

    @Environment(LibraryStore.self) private var library
    @Environment(DaemonStore.self) private var daemon

    var body: some View {
        Button {
            library.select(repo: edition.repo)
        } label: {
            HStack {
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: edition.repo)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Text(verbatim: edition.summary(daemon.sources))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                FitMark(fit: edition.fit)
                Image(systemName: "chevron.right")
                    .font(.caption)
                    .foregroundStyle(.tertiary)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .shaded(by: edition.fit)
        .help("Show this edition")
        .accessibilityIdentifier("edition-\(edition.spec)")
    }
}
