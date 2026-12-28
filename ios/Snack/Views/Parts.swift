import SwiftUI

struct Avatar: View {
    let initials: String
    let color: Int
    var size: CGFloat = 36

    var body: some View {
        Text(initials)
            .font(.system(size: size * 0.38, weight: .semibold))
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(Color(uiColor: Palette.avatar(color)), in: Circle())
            .accessibilityHidden(true)
    }
}

/// A line that needs attention, with the buttons the engine offers.
struct NoticeView: View {
    let notice: Notice
    var sides = UIEdgeInsets.zero
    let press: (EngineButton) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(notice.text).font(.footnote).foregroundStyle(Color.text).fixedSize(horizontal: false, vertical: true)
            if !notice.buttons.isEmpty {
                HStack(spacing: 8) {
                    ForEach(notice.buttons, id: \.self) { button in
                        Button(button.title) { press(button) }
                            .font(.footnote.weight(.semibold))
                            .padding(.horizontal, 12).padding(.vertical, 6).frame(minHeight: 32)
                            .background(Color.raised, in: Capsule())
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 14).padding(.vertical, 10)
        .padding(.leading, sides.left).padding(.trailing, sides.right)
        .background(notice.danger ? Color.danger.opacity(0.28) : Color.strong.opacity(0.3))
    }
}

struct IconButton: View {
    let symbol: String
    let label: String
    var mark = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 18, weight: .medium))
                .frame(width: 44, height: 44)
                .overlay(alignment: .topTrailing) {
                    if mark { Circle().fill(Color.danger).frame(width: 9, height: 9).offset(x: -8, y: 9) }
                }
                .contentShape(Rectangle())
        }
        .foregroundStyle(Color.dim)
        .accessibilityLabel(label)
    }
}

/// A message in full, to select parts of it.
struct WholeMessageView: View {
    let title: String
    let text: String

    var body: some View {
        SelectableText(text: text)
            .safeAreaInset(edge: .top) {
                Text(title).font(.headline).foregroundStyle(Color.text).padding(.top, 24).padding(.bottom, 8)
                    .frame(maxWidth: .infinity).background(Color.panel)
            }
            .background(Color.panel)
    }
}

private struct SelectableText: UIViewRepresentable {
    let text: String

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.isEditable = false
        view.backgroundColor = .clear
        view.textColor = Palette.text
        view.font = .preferredFont(forTextStyle: .body)
        view.adjustsFontForContentSizeCategory = true
        view.textContainerInset = UIEdgeInsets(top: 12, left: 14, bottom: 24, right: 14)
        view.text = text
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) { if view.text != text { view.text = text } }
}
