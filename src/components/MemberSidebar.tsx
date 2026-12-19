import type { MemberSummary } from "../types";
import { localpart } from "../utils";
import Avatar from "./Avatar";
import { CloseIcon, LockIcon, UsersIcon } from "./Icons";

interface MemberSidebarProps {
  roomName: string | null;
  members: MemberSummary[];
  typingUsers: MemberSummary[];
  encrypted: boolean;
  drawerOpen: boolean;
  onCloseDrawer: () => void;
}

export default function MemberSidebar({
  roomName,
  members,
  typingUsers,
  encrypted,
  drawerOpen,
  onCloseDrawer,
}: MemberSidebarProps) {
  const typingIds = new Set(typingUsers.map((user) => user.userId));
  const sorted = [...members].sort((a, b) => {
    if (a.isOwn !== b.isOwn) return a.isOwn ? 1 : -1;
    return a.displayName.localeCompare(b.displayName, undefined, { sensitivity: "base" });
  });

  return (
    <aside
      className={`member-sidebar ${drawerOpen ? "drawer-open" : ""}`}
      aria-label="Room members"
    >
      <div className="member-head">
        <div className="member-head-title">
          <UsersIcon size={17} />
          <span>Members</span>
          {members.length > 0 ? <span className="member-count">{members.length}</span> : null}
        </div>
        <button
          className="icon-btn mobile-only"
          type="button"
          onClick={onCloseDrawer}
          aria-label="Close members"
        >
          <CloseIcon size={18} />
        </button>
      </div>

      {!roomName ? (
        <div className="member-empty">
          <p>Open a room to see who is in it.</p>
        </div>
      ) : (
        <>
          <div className="member-room-label" title={roomName}>
            {roomName}
          </div>
          {encrypted ? (
            <div className="member-encryption-note">
              <LockIcon size={14} />
              <span>Messages here are end-to-end encrypted.</span>
            </div>
          ) : null}
          <div className="member-scroll">
            <ul className="member-items">
              {sorted.map((member) => {
                const typing = typingIds.has(member.userId);
                const handle = `@${localpart(member.userId)}`;
                return (
                  <li key={member.userId} className={`member-row ${typing ? "typing" : ""}`}>
                    <Avatar name={member.displayName} seed={member.userId} size="sm" />
                    <div className="member-body">
                      <div className="member-name-row">
                        <span className="member-name">{member.displayName}</span>
                        {member.isOwn ? <span className="chip-you">you</span> : null}
                      </div>
                      <span className="member-sub">
                        {typing ? "typing…" : handle}
                      </span>
                    </div>
                  </li>
                );
              })}
            </ul>
            {members.length === 0 ? (
              <p className="member-empty-text">No member details loaded yet.</p>
            ) : null}
          </div>
        </>
      )}
    </aside>
  );
}
