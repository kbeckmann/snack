import SwiftUI
import UIKit

/// Snack's colors, the same as in the desktop's src/ui/style.rs.
enum Palette {
    static let window = rgb(0x2E3440)
    static let panel = rgb(0x303744)
    static let surface = rgb(0x3B4252)
    static let raised = rgb(0x434C5E)
    static let border = rgb(0x4C566A)
    static let text = rgb(0xECEFF4)
    static let dim = rgb(0xD8DEE9)
    static let muted = rgb(0x9AA4B6)
    static let accent = rgb(0x88C0D0)
    static let strong = rgb(0x5E81AC)
    static let danger = rgb(0xBF616A)
    /// Red text needs more light than a red surface.
    static let dangerText = rgb(0xE08A92)
    static let warning = rgb(0xD08770)
    static let sidebar = rgb(0x292E39)
    static let footer = rgb(0x242933)
    static let selected = rgb(0x5E81AC, 0.35)
    static let mention = rgb(0xD08770, 0.19)
    static let match = rgb(0xEBCB8B, 0.13)
    static let currentMatch = rgb(0xEBCB8B, 0.33)
    static let online = rgb(0xA3BE8C)
    static let away = rgb(0xEBCB8B)

    private static let avatars = [0xBF616A, 0xD08770, 0xC9A55A, 0x8FAE76, 0xB48EAD, 0x5E81AC, 0x6FA8B8, 0x81A1C1].map { rgb($0) }
    static func avatar(_ index: Int) -> UIColor { avatars[abs(index % avatars.count)] }

    private static func rgb(_ value: Int, _ alpha: CGFloat = 1) -> UIColor {
        UIColor(red: CGFloat(value >> 16 & 255) / 255, green: CGFloat(value >> 8 & 255) / 255, blue: CGFloat(value & 255) / 255, alpha: alpha)
    }
}

extension Color {
    static let window = Color(uiColor: Palette.window)
    static let panel = Color(uiColor: Palette.panel)
    static let surface = Color(uiColor: Palette.surface)
    static let raised = Color(uiColor: Palette.raised)
    static let border = Color(uiColor: Palette.border)
    static let text = Color(uiColor: Palette.text)
    static let dim = Color(uiColor: Palette.dim)
    static let muted = Color(uiColor: Palette.muted)
    static let snackAccent = Color(uiColor: Palette.accent)
    static let strong = Color(uiColor: Palette.strong)
    static let danger = Color(uiColor: Palette.danger)
    static let dangerText = Color(uiColor: Palette.dangerText)
    static let warning = Color(uiColor: Palette.warning)
    static let sidebar = Color(uiColor: Palette.sidebar)
    static let footer = Color(uiColor: Palette.footer)
    static let selectedRow = Color(uiColor: Palette.selected)
}
