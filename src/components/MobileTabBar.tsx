import type { MobileTab } from "../types";
import { ChatIcon, HomeIcon, HashIcon, UsersIcon } from "./Icons";

interface MobileTabBarProps {
  active: MobileTab;
  unread: number;
  onSelect: (tab: MobileTab) => void;
}

const TABS: { id: MobileTab; label: string; icon: typeof HomeIcon }[] = [
  { id: "spaces", label: "Spaces", icon: HomeIcon },
  { id: "rooms", label: "Rooms", icon: HashIcon },
  { id: "chat", label: "Chat", icon: ChatIcon },
  { id: "members", label: "People", icon: UsersIcon },
];

export default function MobileTabBar({ active, unread, onSelect }: MobileTabBarProps) {
  return (
    <nav className="mobile-tabbar" aria-label="Main navigation">
      {TABS.map((tab) => {
        const TabIcon = tab.icon;
        const isActive = active === tab.id;
        return (
          <button
            key={tab.id}
            type="button"
            className={`mobile-tab ${isActive ? "active" : ""}`}
            onClick={() => onSelect(tab.id)}
            aria-pressed={isActive}
          >
            <span className="mobile-tab-icon-wrap">
              <TabIcon size={21} />
              {tab.id === "chat" && unread > 0 && !isActive ? (
                <span className="mobile-tab-badge" aria-label={`${unread} unread`} />
              ) : null}
            </span>
            <span className="mobile-tab-label">{tab.label}</span>
          </button>
        );
      })}
    </nav>
  );
}
