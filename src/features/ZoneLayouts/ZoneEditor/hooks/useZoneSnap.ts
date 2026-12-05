import type { Zone } from '@/types/zoneLayout';

const SNAP_THRESHOLD = 0.2; // Percentage threshold for snapping

interface SnapPoints {
  x: number[]; // Vertical lines (left/right edges)
  y: number[]; // Horizontal lines (top/bottom edges)
}

/**
 * Get all snap points from other zones (excluding the current zone)
 */
export function getSnapPoints(zones: Zone[], excludeZoneId: string): SnapPoints {
  const xPoints = new Set<number>([0, 100]); // Container boundaries
  const yPoints = new Set<number>([0, 100]); // Container boundaries

  zones.forEach((zone) => {
    if (zone.id === excludeZoneId) return;

    // Add left and right edges
    xPoints.add(zone.x);
    xPoints.add(zone.x + zone.width);

    // Add top and bottom edges
    yPoints.add(zone.y);
    yPoints.add(zone.y + zone.height);
  });

  return {
    x: Array.from(xPoints).sort((a, b) => a - b),
    y: Array.from(yPoints).sort((a, b) => a - b),
  };
}

/**
 * Snap a value to the nearest snap point within threshold
 */
function snapToPoint(value: number, snapPoints: number[], threshold: number): number {
  for (const point of snapPoints) {
    const distance = Math.abs(value - point);
    if (distance <= threshold) {
      return point;
    }
  }
  return value;
}

/**
 * Snap zone edges to other zones' boundaries
 */
export function snapZoneEdges(
  zone: Zone,
  zones: Zone[],
  excludeZoneId: string
): Zone {
  const snapPoints = getSnapPoints(zones, excludeZoneId);
  const left = snapToPoint(zone.x, snapPoints.x, SNAP_THRESHOLD);
  const right = snapToPoint(zone.x + zone.width, snapPoints.x, SNAP_THRESHOLD);
  const top = snapToPoint(zone.y, snapPoints.y, SNAP_THRESHOLD);
  const bottom = snapToPoint(zone.y + zone.height, snapPoints.y, SNAP_THRESHOLD);

  // Calculate new position and size from snapped edges
  const newX = left;
  const newY = top;
  const newWidth = right - left;
  const newHeight = bottom - top;

  // Ensure minimum size
  const minSize = 5;
  const finalWidth = Math.max(newWidth, minSize);
  const finalHeight = Math.max(newHeight, minSize);

  // Adjust position if width/height was clamped
  let finalX = newX;
  let finalY = newY;
  if (finalWidth > newWidth) {
    // If we had to increase width, try to maintain the right edge
    finalX = Math.max(0, right - finalWidth);
  }
  if (finalHeight > newHeight) {
    // If we had to increase height, try to maintain the bottom edge
    finalY = Math.max(0, bottom - finalHeight);
  }

  // Clamp to container bounds
  finalX = Math.max(0, Math.min(100 - finalWidth, finalX));
  finalY = Math.max(0, Math.min(100 - finalHeight, finalY));

  return {
    ...zone,
    x: finalX,
    y: finalY,
    width: finalWidth,
    height: finalHeight,
  };
}

/**
 * Snap a zone that is being moved to other zones' boundaries, keeping its size: either
 * edge along each axis can snap, and the nearer snap wins
 */
export function snapZonePosition(zone: Zone, zones: Zone[], excludeZoneId: string): Zone {
  const snapPoints = getSnapPoints(zones, excludeZoneId);

  const snapAxis = (start: number, size: number, points: number[]) => {
    const end = start + size;
    const leading = snapToPoint(start, points, SNAP_THRESHOLD);
    const trailing = snapToPoint(end, points, SNAP_THRESHOLD);
    const leadingSnaps = leading !== start;
    const trailingSnaps = trailing !== end;

    let snapped = start;
    if (leadingSnaps && (!trailingSnaps || Math.abs(leading - start) <= Math.abs(trailing - end))) {
      snapped = leading;
    } else if (trailingSnaps) {
      snapped = trailing - size;
    }
    return Math.max(0, Math.min(100 - size, snapped));
  };

  return {
    ...zone,
    x: snapAxis(zone.x, zone.width, snapPoints.x),
    y: snapAxis(zone.y, zone.height, snapPoints.y),
  };
}

// Tolerance for floating point comparisons of percentages
const EPSILON = 1e-6;
const MIN_ZONE_SIZE = 5;

function rangesOverlap(aStart: number, aEnd: number, bStart: number, bEnd: number): boolean {
  return aStart < bEnd - EPSILON && aEnd > bStart + EPSILON;
}

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

/**
 * Check if two zones overlap (touching edges don't count)
 */
export function zonesOverlap(zone1: Zone, zone2: Zone): boolean {
  return (
    rangesOverlap(zone1.x, zone1.x + zone1.width, zone2.x, zone2.x + zone2.width) &&
    rangesOverlap(zone1.y, zone1.y + zone1.height, zone2.y, zone2.y + zone2.height)
  );
}

/**
 * Zones that can block a zone: all others, except any it already overlaps (so existing
 * overlaps don't trap it)
 */
function blockingZones(zone: Zone, zones: Zone[], excludeZoneId: string): Zone[] {
  return zones.filter((other) => other.id !== excludeZoneId && !zonesOverlap(zone, other));
}

/**
 * Moves a zone from its current position towards (targetX, targetY), stopping against
 * other zones and the container instead of overlapping them. It moves horizontally
 * first, then vertically, so the zone slides along the edges it runs into.
 */
export function moveZoneWithoutOverlap(
  zone: Zone,
  targetX: number,
  targetY: number,
  zones: Zone[],
  excludeZoneId: string
): Zone {
  const others = blockingZones(zone, zones, excludeZoneId);

  let x = clamp(targetX, 0, 100 - zone.width);
  for (const other of others) {
    if (!rangesOverlap(zone.y, zone.y + zone.height, other.y, other.y + other.height)) continue;
    if (x > zone.x && other.x >= zone.x + zone.width - EPSILON) {
      x = Math.min(x, other.x - zone.width);
    } else if (x < zone.x && other.x + other.width <= zone.x + EPSILON) {
      x = Math.max(x, other.x + other.width);
    }
  }

  let y = clamp(targetY, 0, 100 - zone.height);
  for (const other of others) {
    if (!rangesOverlap(x, x + zone.width, other.x, other.x + other.width)) continue;
    if (y > zone.y && other.y >= zone.y + zone.height - EPSILON) {
      y = Math.min(y, other.y - zone.height);
    } else if (y < zone.y && other.y + other.height <= zone.y + EPSILON) {
      y = Math.max(y, other.y + other.height);
    }
  }

  return { ...zone, x, y };
}

/**
 * Limits a resize so the zone doesn't grow into other zones: each edge that moves
 * outwards stops at the first zone in its way. `previous` is the zone before this step,
 * `proposed` the resized zone. Returns `previous` if no valid size remains.
 */
export function resizeZoneWithoutOverlap(
  previous: Zone,
  proposed: Zone,
  zones: Zone[],
  excludeZoneId: string
): Zone {
  const others = blockingZones(previous, zones, excludeZoneId);

  let left = Math.max(0, proposed.x);
  let right = Math.min(100, proposed.x + proposed.width);
  let top = Math.max(0, proposed.y);
  let bottom = Math.min(100, proposed.y + proposed.height);

  // The area the zone spans before and after the resize, along each axis
  const spanLeft = Math.min(left, previous.x);
  const spanRight = Math.max(right, previous.x + previous.width);
  const spanTop = Math.min(top, previous.y);
  const spanBottom = Math.max(bottom, previous.y + previous.height);

  for (const other of others) {
    const otherRight = other.x + other.width;
    const otherBottom = other.y + other.height;

    if (rangesOverlap(spanTop, spanBottom, other.y, otherBottom)) {
      if (left < previous.x && otherRight <= previous.x + EPSILON) left = Math.max(left, otherRight);
      if (right > previous.x + previous.width && other.x >= previous.x + previous.width - EPSILON) {
        right = Math.min(right, other.x);
      }
    }

    if (rangesOverlap(spanLeft, spanRight, other.x, otherRight)) {
      if (top < previous.y && otherBottom <= previous.y + EPSILON) top = Math.max(top, otherBottom);
      if (bottom > previous.y + previous.height && other.y >= previous.y + previous.height - EPSILON) {
        bottom = Math.min(bottom, other.y);
      }
    }
  }

  const resized: Zone = { ...proposed, x: left, y: top, width: right - left, height: bottom - top };

  if (
    resized.width < MIN_ZONE_SIZE - EPSILON ||
    resized.height < MIN_ZONE_SIZE - EPSILON ||
    others.some((other) => zonesOverlap(resized, other))
  ) {
    return previous;
  }

  return resized;
}
