import DedupdClient
import SwiftUI

/// Other repositories a model's details point to; a click opens one.
struct RelatedModels: View {
    let title: String
    let hits: [SearchHit]

    @Environment(DiscoverStore.self) private var discover

    var body: some View {
        if !hits.isEmpty {
            InspectorSection(title: title) {
                ForEach(hits) { hit in
                    Button {
                        discover.open(hit.id)
                    } label: {
                        HStack {
                            Text(hit.id)
                                .lineLimit(1)
                                .truncationMode(.middle)
                            Spacer()
                            FitMark(fit: hit.fit)
                            FormatBadges(formats: hit.meta.formats)
                        }
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("related-\(hit.id)")
                }
            }
        }
    }
}

extension HubModel {
    /// This model in another package, what runs on this Mac first.
    var otherEditions: [SearchHit] {
        let editions = related.filter { !family.key.isEmpty && $0.family.key == family.key }
        return editions.filter(\.fit.runs) + editions.filter { !$0.fit.runs }
    }

    /// Models of their own that were made from the same one.
    var otherModels: [SearchHit] {
        related.filter { family.key.isEmpty || $0.family.key != family.key }
    }
}
