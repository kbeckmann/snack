import SwiftUI

/// The left panel: rooms, direct chats and the account.
struct SidebarView: View {
    let model: AppModel
    @State private var joining = false
    @State private var showsEarlier = false
    @State private var leaving: Sidebar.Row?
    @State private var forgetting = false

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(model.sidebar.server).font(.headline).foregroundStyle(Color.text).lineLimit(1)
                Spacer()
                IconButton(symbol: "plus", label: "Join a room") { joining = true }
            }
            .padding(.leading, 16).padding(.trailing, 4).frame(minHeight: 50)
            Divider().overlay(Color.footer)
            ScrollView {
                // Not lazy: a lazy stack kept showing old rows when a group got
                // another id while the join sheet closed.
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(model.sidebar.groups) { group in section(group) }
                }
                .padding(.horizontal, 8).padding(.vertical, 8)
            }
            account
        }
        .background(Color.sidebar)
        .sheet(isPresented: $joining) { JoinView(model: model) }
        .confirmationDialog("Leave \(leaving?.title ?? "")?", isPresented: Binding(get: { leaving != nil }, set: { if !$0 { leaving = nil } }),
                            titleVisibility: .visible, presenting: leaving) { row in
            Button("Leave Room", role: .destructive) { model.send("close", ["jid": .text(row.jid)]) }
        }
    }

    @ViewBuilder private func section(_ group: Sidebar.Group) -> some View {
        if group.kind == .earlier {
            Button { withAnimation(.snappy) { showsEarlier.toggle() } } label: {
                HStack(spacing: 0) {
                    title(group.title)
                    Image(systemName: "chevron.right").font(.caption2.weight(.semibold)).rotationEffect(.degrees(showsEarlier ? 90 : 0))
                        // As the title.
                        .padding(.top, 14).padding(.bottom, 4)
                }
                    .foregroundStyle(Color.muted).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityValue(showsEarlier ? "Shown" : "Hidden")
        } else {
            title(group.title)
        }
        if group.kind != .earlier || showsEarlier {
            ForEach(group.rows) { row in
                Button { model.open(row) } label: { SidebarRow(row: row) }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(row.active ? .isSelected : [])
                    .contextMenu {
                        switch row.kind {
                        case .room: Button("Leave Room", systemImage: "rectangle.portrait.and.arrow.right", role: .destructive) { leaving = row }
                        case .chat: Button("Close Chat", systemImage: "xmark") { model.send("close", ["jid": .text(row.jid)]) }
                        case .pending:
                            if row.failed == true { Button("Retry Join", systemImage: "arrow.clockwise") { model.send("retry_join", ["jid": .text(row.jid)]) } }
                            Button("Remove Room", systemImage: "trash", role: .destructive) { model.send("close", ["jid": .text(row.jid)]) }
                        case .earlier: Button("Open Chat", systemImage: "bubble.left") { model.open(row) }
                        }
                    }
            }
            if group.rows.isEmpty {
                Text(group.kind == .rooms ? "No rooms yet. Join one with +." : "Message someone from a room's list of people.")
                    .font(.footnote).foregroundStyle(Color.muted).padding(.horizontal, 8).padding(.bottom, 6)
            }
        }
    }

    private func title(_ text: String) -> some View {
        Text(text).font(.caption.weight(.semibold)).foregroundStyle(Color.muted).lineLimit(1)
            .padding(.horizontal, 8).padding(.top, 14).padding(.bottom, 4)
            .accessibilityAddTraits(.isHeader)
    }

    private var account: some View {
        HStack(spacing: 10) {
            Avatar(initials: model.session.initials, color: model.session.color, size: 34)
            VStack(alignment: .leading, spacing: 1) {
                Text(model.session.name).font(.subheadline.weight(.semibold)).foregroundStyle(Color.text)
                Text(model.session.reconnecting ? "Reconnecting…" : "Online").font(.caption)
                    .foregroundStyle(model.session.reconnecting ? Color(uiColor: Palette.away) : Color(uiColor: Palette.online))
            }
            .lineLimit(1)
            Spacer(minLength: 0)
            Menu {
                Section(model.session.jid) {
                    if model.session.reconnecting { Button("Reconnect Now", systemImage: "arrow.clockwise") { model.send("reconnect") } }
                    Button("Log Out", systemImage: "rectangle.portrait.and.arrow.right") { model.send("disconnect") }
                    Button("Log Out and Forget Password", systemImage: "trash", role: .destructive) { forgetting = true }
                }
            } label: {
                Image(systemName: "gearshape").font(.system(size: 18)).foregroundStyle(Color.dim).frame(width: 44, height: 44)
            }
            .accessibilityLabel("Account")
        }
        .padding(.leading, 14).padding(.trailing, 4).padding(.vertical, 6)
        .background(Color.footer.ignoresSafeArea())
        .confirmationDialog("Forget the saved password on this device?", isPresented: $forgetting, titleVisibility: .visible) {
            Button("Log Out and Forget", role: .destructive) {
                model.send("disconnect")
                model.send("forget_login")
            }
        }
    }
}

private struct SidebarRow: View {
    let row: Sidebar.Row

    var body: some View {
        HStack(spacing: 10) {
            if row.kind == .room || row.kind == .pending {
                Image(systemName: "number").font(.system(size: 16, weight: .medium)).foregroundStyle(Color.muted).frame(width: 26)
            } else {
                Avatar(initials: row.initials, color: row.color, size: 26)
            }
            VStack(alignment: .leading, spacing: 1) {
                Text(row.title).font(.body.weight(row.unread ? .semibold : .regular))
                    .foregroundStyle(row.unread || row.active ? Color.text : row.kind == .room || row.kind == .chat ? Color.dim : Color.muted)
                if let detail = row.detail { Text(detail).font(.caption).foregroundStyle(row.failed == true ? Color.dangerText : Color.muted) }
            }
            .lineLimit(1)
            Spacer(minLength: 0)
            if let time = row.time { Text(Times.recent(time)).font(.caption).foregroundStyle(Color.muted) }
            if row.unread { Circle().fill(Color.warning).frame(width: 9, height: 9).accessibilityHidden(true) }
        }
        .padding(.horizontal, 8).frame(minHeight: 44)
        .background(row.active ? Color.selectedRow : .clear, in: RoundedRectangle(cornerRadius: 8))
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityValue(row.unread ? "Unread" : "")
    }
}

struct JoinView: View {
    let model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var address = ""
    @State private var save = true
    @State private var asked = false
    @FocusState private var focused: Bool

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("room@rooms.example.org", text: $address)
                        .focused($focused).keyboardType(.emailAddress).textInputAutocapitalization(.never).autocorrectionDisabled()
                        .submitLabel(.join).onSubmit(join)
                    Toggle("Join again at every login", isOn: $save).tint(Color.strong)
                } footer: {
                    if let error = model.session.join.error { Text(error).foregroundStyle(Color.dangerText) }
                }
                .listRowBackground(Color.surface)
            }
            .scrollContentBackground(.hidden)
            .background(Color.panel)
            .navigationTitle("Join a Room")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    if model.session.join.joining { ProgressView() } else { Button("Join", action: join).disabled(trimmed.isEmpty) }
                }
            }
        }
        .presentationDetents([.medium, .large])
        .onAppear { focused = true }
        .onDisappear { model.send("dismiss_join") }
        // The engine opens the room by itself, also one that is joined already.
        .onChange(of: model.conversation.jid) { _, new in
            if asked, new?.lowercased() == trimmed.lowercased() { dismiss(); model.showChat() }
        }
        .onChange(of: model.session.join.joining) { old, new in
            if asked, old, !new, model.session.join.error == nil { dismiss(); model.showChat() }
        }
    }

    private var trimmed: String { address.trimmingCharacters(in: .whitespacesAndNewlines) }

    private func join() {
        guard !trimmed.isEmpty, !model.session.join.joining else { return }
        asked = true
        model.send("join", ["jid": .text(trimmed), "save": .bool(save)])
    }
}
