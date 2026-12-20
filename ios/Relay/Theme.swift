import SwiftUI

/// Discord-style dark palette and small shared controls.
enum Theme {
    static let background = Color(hex: 0x1E1F22)
    static let sidebar = Color(hex: 0x2B2D31)
    static let panel = Color(hex: 0x232428)
    static let chat = Color(hex: 0x313338)
    static let composer = Color(hex: 0x383A40)
    static let accent = Color(hex: 0x5865F2)
    static let accentSoft = Color(hex: 0x4752C4)
    static let text = Color(hex: 0xF2F3F5)
    static let muted = Color(hex: 0x949BA4)
    static let divider = Color(hex: 0x3F4147)
    static let danger = Color(hex: 0xDA373C)
    static let success = Color(hex: 0x23A559)
    static let warning = Color(hex: 0xF0B232)

    static let avatarPalette: [Color] = [
        Color(hex: 0x5865F2), Color(hex: 0xEB459E), Color(hex: 0x23A559),
        Color(hex: 0xF0B232), Color(hex: 0xED4245), Color(hex: 0x3BA55D),
        Color(hex: 0x7289DA), Color(hex: 0xB45BF0),
    ]

    static func avatarColor(for id: String) -> Color {
        let hash = id.unicodeScalars.reduce(0) { ($0 &* 31 &+ Int($1.value)) & 0x7FFFFFFF }
        return avatarPalette[hash % avatarPalette.count]
    }
}

extension Color {
    init(hex: UInt32) {
        self.init(
            .sRGB,
            red: Double((hex >> 16) & 0xFF) / 255,
            green: Double((hex >> 8) & 0xFF) / 255,
            blue: Double(hex & 0xFF) / 255,
            opacity: 1
        )
    }
}

/// Round initial badge used in lists and message rows.
struct AvatarView: View {
    let name: String
    let id: String
    var size: CGFloat = 36

    var body: some View {
        Text(String(name.prefix(2)).uppercased())
            .font(.system(size: size * 0.38, weight: .semibold))
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(Theme.avatarColor(for: id), in: Circle())
    }
}

struct RoundIconButton: View {
    let systemName: String
    var tint: Color = Theme.muted
    var background: Color = Theme.composer
    var size: CGFloat = 34
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: systemName)
                .font(.system(size: size * 0.42, weight: .semibold))
                .foregroundStyle(tint)
                .frame(width: size, height: size)
                .background(background, in: Circle())
        }
        .buttonStyle(.plain)
    }
}

extension View {
    func relayBackground() -> some View {
        background(Theme.background.ignoresSafeArea())
    }
}
