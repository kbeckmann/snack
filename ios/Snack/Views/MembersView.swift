import SwiftUI

/// The right panel: what the room is about and who is in it.
struct MembersView: View {
    let model: AppModel

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 2) {
                VStack(alignment: .leading, spacing: 8) {
                    Text("# \(model.conversation.title)").font(.title3.weight(.semibold)).foregroundStyle(Color.text)
                    if !model.conversation.detail.isEmpty {
                        Text(model.conversation.detail).font(.callout).foregroundStyle(Color.dim).textSelection(.enabled)
                    }
                    ForEach(model.conversation.notices ?? [], id: \.self) { notice in
                        Label(notice, systemImage: "exclamationmark.shield").font(.footnote).foregroundStyle(Color.warning)
                    }
                }
                .padding(.horizontal, 8).padding(.top, 14)
                Text("People (\(model.members.members.count))").font(.caption.weight(.semibold)).foregroundStyle(Color.muted)
                    .padding(.horizontal, 8).padding(.top, 18).padding(.bottom, 4)
                    .accessibilityAddTraits(.isHeader)
                ForEach(model.members.members) { member in
                    // Not a disabled button, whose gray looks like someone who left.
                    if member.jid == nil {
                        MemberRow(member: member)
                    } else {
                        Button { model.message(member) } label: { MemberRow(member: member) }
                            .buttonStyle(.plain)
                            .accessibilityHint("Opens a direct chat")
                    }
                }
            }
            .padding(.horizontal, 8).padding(.bottom, 16)
        }
        .background(Color.sidebar)
    }
}

private struct MemberRow: View {
    let member: Members.Member

    var body: some View {
        HStack(spacing: 10) {
            Avatar(initials: member.initials, color: member.color, size: 32)
                .overlay(alignment: .bottomTrailing) {
                    Circle().fill(color).frame(width: 11, height: 11).overlay(Circle().stroke(Color.sidebar, lineWidth: 2)).offset(x: 2, y: 2)
                }
            VStack(alignment: .leading, spacing: 1) {
                Text(member.me ? "\(member.name) (you)" : member.name).font(.body).foregroundStyle(Color.text)
                if let detail = member.detail { Text(detail).font(.caption).foregroundStyle(Color.muted) }
            }
            .lineLimit(1)
            Spacer(minLength: 0)
            if member.jid != nil { Image(systemName: "bubble.left").font(.footnote).foregroundStyle(Color.muted).accessibilityHidden(true) }
        }
        .padding(.horizontal, 8).frame(minHeight: 46)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityValue(member.presence.rawValue)
    }

    private var color: Color {
        switch member.presence {
        case .online: Color(uiColor: Palette.online)
        case .away: Color(uiColor: Palette.away)
        case .busy: .danger
        }
    }
}
