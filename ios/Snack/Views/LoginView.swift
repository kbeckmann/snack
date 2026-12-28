import SwiftUI

struct LoginView: View {
    let model: AppModel
    @State private var address = ""
    @State private var password = ""
    @State private var remember = true
    @State private var filled = false
    @FocusState private var focus: Field?

    private enum Field { case address, password }

    private var login: Session.Login { model.session.login }
    private var busy: Bool { model.session.phase != .login || login.unlocking }

    var body: some View {
        ScrollView {
            VStack(spacing: 18) {
                VStack(spacing: 6) {
                    Text("Snack").font(.largeTitle.weight(.bold)).foregroundStyle(Color.text)
                    Text("Log in to your XMPP account").font(.callout).foregroundStyle(Color.muted)
                }
                .padding(.top, 48).padding(.bottom, 10)
                if let stopped = model.stopped { failure(stopped) } else { form }
            }
            .frame(maxWidth: 420)
            .padding(.horizontal, 24)
            .frame(maxWidth: .infinity)
        }
        .scrollBounceBehavior(.basedOnSize)
        .scrollDismissesKeyboard(.interactively)
        .background(Color.window.ignoresSafeArea())
        .onAppear(perform: fill)
        .onChange(of: model.session.phase) { fill() }
        .onChange(of: login.jid) { fill() }
        // A wrong password has to be typed again.
        .onChange(of: login.error) { _, error in
            if error != nil { password = ""; focus = .password }
        }
    }

    /// Takes the remembered address, once, and never over what was typed.
    private func fill() {
        guard model.session.phase == .login, !filled, !login.jid.isEmpty else { return }
        filled = true
        if address.isEmpty { (address, remember) = (login.jid, login.remember) }
    }

    private func failure(_ text: String) -> some View {
        VStack(spacing: 14) {
            Text(text).foregroundStyle(Color.dangerText).multilineTextAlignment(.center)
            Button("Start Again") { model.start() }.buttonStyle(.borderedProminent).tint(Color.strong)
        }
    }

    @ViewBuilder private var form: some View {
        VStack(spacing: 12) {
            field { TextField("name@example.org", text: $address)
                .textContentType(.username).keyboardType(.emailAddress).focused($focus, equals: .address)
                .submitLabel(.next).onSubmit { focus = .password }.accessibilityLabel("Address") }
            field { SecureField("Password", text: $password)
                .textContentType(.password).focused($focus, equals: .password)
                .submitLabel(.go).onSubmit(connect) }
            Toggle("Remember me on this device", isOn: $remember).font(.callout).foregroundStyle(Color.dim).tint(Color.strong)
        }
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .disabled(busy || login.blocked)

        if let error = login.error {
            Text(error).font(.callout).foregroundStyle(Color.dangerText).frame(maxWidth: .infinity, alignment: .leading)
        }
        if busy {
            HStack(spacing: 12) {
                ProgressView()
                Text(model.session.phase == .closing ? "Saving…" : login.unlocking ? "Reading the saved password…" : "Connecting…").foregroundStyle(Color.dim)
                Spacer()
                if model.session.phase == .connecting, !model.session.jid.isEmpty || !address.isEmpty { Button("Cancel") { model.send("cancel_login") } }
            }
            .frame(minHeight: 50)
        } else {
            Button(action: connect) { Text("Log In").font(.headline).frame(maxWidth: .infinity, minHeight: 34) }
                .buttonStyle(.borderedProminent).tint(Color.strong)
                .disabled(address.trimmingCharacters(in: .whitespaces).isEmpty || password.isEmpty || login.blocked)
        }
        ForEach(login.messages, id: \.self) { message in
            Text(message).font(.footnote).foregroundStyle(Color.warning).frame(maxWidth: .infinity, alignment: .leading)
        }
        ForEach(login.buttons, id: \.self) { button in
            Button(button.title) { model.press(button) }.font(.callout).frame(minHeight: 36)
        }
        if login.saved, !busy {
            Button("Forget Saved Login", role: .destructive) { model.send("forget_login") }.font(.callout).frame(minHeight: 36)
        }
    }

    private func field(@ViewBuilder _ content: () -> some View) -> some View {
        content().padding(.horizontal, 14).frame(minHeight: 48).foregroundStyle(Color.text)
            .background(Color.surface, in: RoundedRectangle(cornerRadius: 10))
    }

    private func connect() {
        guard !busy, !password.isEmpty else { return }
        focus = nil
        model.send("login", ["jid": .text(address.trimmingCharacters(in: .whitespaces)), "password": .text(password), "remember": .bool(remember)])
    }
}
