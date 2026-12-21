import type { RoomSummary } from "../types";
import { initials } from "../utils";
import Avatar from "./Avatar";
import { CloseIcon, HomeIcon, PlanetIcon, PlusIcon } from "./Icons";

interface SpaceRailProps {
  rooms: RoomSummary[];
  spaces: RoomSummary[];
  selectedSpaceId: string | null;
  onSelectSpace: (spaceId: string | null) => void;
  drawerOpen: boolean;
  onCloseDrawer: () => void;
  sessionName: string;
  sessionUserId: string;
  onNew: () => void;
}

function spaceUnread(space: RoomSummary, allRooms: RoomSummary[]): number {
  let total = space.unread;
  for (const room of allRooms) {
    if (!room.isSpace && room.parentSpaceIds.includes(space.id)) {
      total += room.unread;
    }
  }
  return total;
}

export default function SpaceRail({
  rooms,
  spaces,
  selectedSpaceId,
  onSelectSpace,
  drawerOpen,
  onCloseDrawer,
  sessionName,
  sessionUserId,
  onNew,
}: SpaceRailProps) {
  const joined = rooms.filter((room) => !room.isSpace);
  const homeUnread = joined
    .filter((room) => room.parentSpaceIds.length === 0)
    .reduce((total, room) => total + room.unread, 0);

  return (
    <aside className={`space-rail ${drawerOpen ? "drawer-open" : ""}`} aria-label="Spaces">
      <div className="drawer-mobile-head">
        <span>Spaces</span>
        <button className="icon-btn" type="button" onClick={onCloseDrawer} aria-label="Close spaces">
          <CloseIcon size={18} />
        </button>
      </div>

      <div className="rail-scroll">
        <button
          type="button"
          className={`rail-btn rail-home ${selectedSpaceId === null ? "active" : ""}`}
          onClick={() => onSelectSpace(null)}
          aria-label="Home: all rooms"
          aria-pressed={selectedSpaceId === null}
          title="Home — all rooms"
        >
          <span className="rail-active-bar" aria-hidden="true" />
          <HomeIcon size={24} />
          {homeUnread > 0 ? <span className="rail-unread-dot" aria-hidden="true" /> : null}
        </button>

        <div className="rail-divider" role="separator" />

        {spaces.map((space) => {
          const active = selectedSpaceId === space.id;
          const unread = spaceUnread(space, rooms);
          return (
            <button
              key={space.id}
              type="button"
              className={`rail-btn rail-space ${active ? "active" : ""}`}
              onClick={() => onSelectSpace(space.id)}
              aria-label={`Space: ${space.name}`}
              aria-pressed={active}
              title={space.name}
            >
              <span className="rail-active-bar" aria-hidden="true" />
              {space.avatarUrl ? (
                <Avatar name={space.name} seed={space.id} size="lg" square />
              ) : (
                <span className="rail-space-glyph" aria-hidden="true">
                  {initials(space.name) || <PlanetIcon size={20} />}
                </span>
              )}
              <span className="rail-space-name">{space.name}</span>
              {unread > 0 ? <span className="rail-unread-dot" aria-hidden="true" /> : null}
            </button>
          );
        })}

        <button
          type="button"
          className="rail-btn rail-add"
          onClick={onNew}
          aria-label="Create or join a space"
          title="Create or join a space"
        >
          <PlusIcon size={20} />
        </button>

        {spaces.length === 0 ? (
          <div className="rail-empty" title="Spaces will appear here">
            <PlanetIcon size={20} />
          </div>
        ) : null}
      </div>

      <div className="rail-footer">
        <span title={`${sessionName} (${sessionUserId})`}>
          <Avatar name={sessionName} seed={sessionUserId} size="md" />
        </span>
        <span className="rail-online-dot" aria-hidden="true" />
      </div>
    </aside>
  );
}
