import SwiftUI

/// Everything above the messages: the title, notices and the find bar.
struct ChatHeader: View {
    let model: AppModel

    var body: some View {
        let conversation = model.conversation
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                IconButton(symbol: "line.3.horizontal", label: model.sidebar.unread > 0 ? "Conversations, \(model.sidebar.unread) unread" : "Conversations",
                           mark: model.sidebar.unread > 0) { model.togglePanel(.left) }
                Button { if conversation.kind == .room { model.togglePanel(.right) } } label: {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(conversation.kind == .room ? "# \(conversation.title)" : conversation.kind == .chat ? conversation.title : "Snack")
                            .font(.headline).foregroundStyle(Color.text)
                        if conversation.kind != .none, !conversation.detail.isEmpty {
                            Text(conversation.detail).font(.caption).foregroundStyle(Color.muted)
                        }
                    }
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                if conversation.kind != .none {
                    IconButton(symbol: "magnifyingglass", label: model.find.open ? "Close search" : "Search") {
                        model.send(model.find.open ? "find_close" : "find_open")
                    }
                }
                if conversation.kind == .room {
                    IconButton(symbol: "person.2", label: "People, \(conversation.members ?? 0)") { model.togglePanel(.right) }
                }
            }
            .padding(.horizontal, 4)
            .frame(minHeight: 50)
            if model.find.open { FindBar(model: model) }
            Divider().overlay(Color.footer)
            ForEach(model.session.notices.prefix(3)) { notice in
                NoticeView(notice: notice, press: model.press)
                Divider().overlay(Color.footer)
            }
        }
        // Very large text would leave no room for the messages.
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }
}

struct FindBar: View {
    let model: AppModel
    @State private var query = ""
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 0) {
                HStack(spacing: 6) {
                    TextField("Find", text: $query)
                        .focused($focused)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.search)
                        // Results are sorted from old to new and start at the newest.
                        .onSubmit { model.send("find_next") }
                    if let result = model.find.result, !result.isEmpty {
                        Text(result).font(.caption.monospacedDigit()).foregroundStyle(Color.muted)
                    }
                }
                .padding(.horizontal, 12).frame(minHeight: 36)
                .background(Color.surface, in: RoundedRectangle(cornerRadius: 10))
                IconButton(symbol: "chevron.up", label: "Previous result") { model.send("find_previous") }.disabled(none)
                IconButton(symbol: "chevron.down", label: "Next result") { model.send("find_next") }.disabled(none)
                IconButton(symbol: "xmark", label: "Close search") { model.send("find_close") }
            }
            Toggle("All conversations", isOn: Binding(get: { model.find.all ?? false }, set: { model.send("find_all", ["all": .bool($0)]) }))
                .font(.footnote).foregroundStyle(Color.dim).tint(Color.strong).padding(.trailing, 12)
            if let error = model.find.error { Text(error).font(.footnote).foregroundStyle(Color.dangerText) }
        }
        .padding(.leading, 12).padding(.bottom, 8)
        .onAppear {
            query = model.find.query ?? ""
            focused = true
        }
        .onChange(of: query) { _, new in if new != model.find.query { model.send("find", ["query": .text(new)]) } }
    }

    private var none: Bool { (model.find.count ?? 0) == 0 }
}

struct EmptyChatView: View {
    let model: AppModel

    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: "bubble.left.and.bubble.right").font(.system(size: 40)).foregroundStyle(Color.border).accessibilityHidden(true)
            Text(model.conversation.title).font(.title3.weight(.semibold)).foregroundStyle(Color.text)
            Text(model.conversation.detail).font(.callout).foregroundStyle(Color.muted)
            Button("Show conversations") { model.togglePanel(.left) }.buttonStyle(.borderedProminent).tint(Color.strong).padding(.top, 8)
        }
        .multilineTextAlignment(.center)
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
