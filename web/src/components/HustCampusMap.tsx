import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import maplibregl from 'maplibre-gl';
import 'maplibre-gl/dist/maplibre-gl.css';
import { Box, Compass, Layers, LocateFixed } from 'lucide-react';
import type { BuildingSummary, CampusGeoJson } from '@/lib/api';
import {
  formatBuildingMarkerLabel,
  formatGateLabel,
  GOVERNED_BUILDINGS,
  HUST_ZONES,
} from '@/lib/hust';
import type { Locale } from '@/lib/i18n';

// Self-hosted CSP-safe WebGL worker
maplibregl.setWorkerUrl('/maplibre-worker.js');

export interface RelocationArc {
  fromLng: number;
  fromLat: number;
  toLng: number;
  toLat: number;
  label: string;
  crossesRoad?: boolean;
}

interface HustCampusMapProps {
  geoJson: CampusGeoJson | undefined;
  buildings: BuildingSummary[];
  selectedBuildingCode: string | null;
  onSelectBuilding: (code: string) => void;
  locale: Locale;
  relocationArcs?: RelocationArc[];
  heightClass?: string;
}

type AnyFeature = {
  type: 'Feature';
  id?: string | number;
  properties: Record<string, unknown>;
  geometry: {
    type: string;
    coordinates: unknown;
  };
};

type AnyFeatureCollection = {
  type: 'FeatureCollection';
  features: AnyFeature[];
};

interface ManagedMarkerItem {
  marker: maplibregl.Marker;
  el: HTMLElement;
  lng: number;
  lat: number;
  priority: number;
  minZoom: number;
  estWidth: number;
  estHeight: number;
}

const EMPTY_FC: AnyFeatureCollection = { type: 'FeatureCollection', features: [] };

const DEFAULT_CENTER: [number, number] = [105.8435, 21.0046];
const DEFAULT_ZOOM = 16.0;
const DEFAULT_PITCH_3D = 42;
const DEFAULT_BEARING = 0;

const MAJOR_ACADEMIC_CODES = new Set([
  'C1',
  'C2',
  'C7',
  'D3',
  'D3-5',
  'D5',
  'D6',
  'D7',
  'D8',
  'D9',
  'TQB',
  'B1',
  'TC',
  'T',
  'NTD',
]);

const SECONDARY_ACADEMIC_CODES = new Set([
  'C3',
  'C4',
  'C5',
  'C9',
  'C10',
  'C1B',
  'C3B',
  'C4B',
  'C10B',
  'D4',
  'B6_HALL',
  'ITIMS',
]);

const STREET_LABELS = [
  { nameVi: 'Đ. Đại Cồ Việt', nameEn: 'Dai Co Viet St.', lng: 105.8451, lat: 21.00756 },
  { nameVi: 'Đ. Giải Phóng', nameEn: 'Giai Phong St.', lng: 105.8413, lat: 21.0056 },
  { nameVi: 'Phố Trần Đại Nghĩa', nameEn: 'Tran Dai Nghia St.', lng: 105.84582, lat: 21.00535 },
  { nameVi: 'Phố Tạ Quang Bửu', nameEn: 'Ta Quang Buu St.', lng: 105.8476, lat: 21.00368 },
  { nameVi: 'Phố Lê Thanh Nghị', nameEn: 'Le Thanh Nghi St.', lng: 105.8468, lat: 21.00178 },
];

function buildingArchitecturalColors(
  code: string,
  summary: BuildingSummary | undefined,
  isAcademic: boolean,
  isSelected: boolean
): { fill: string; stroke: string; dot: string } {
  if (isSelected) {
    return { fill: '#C02135', stroke: '#8F1525', dot: '#FFFFFF' };
  }
  if (summary && (summary.critical_incidents ?? 0) > 0) {
    return { fill: '#DC4C5A', stroke: '#A61B2D', dot: '#C02135' };
  }
  if (code === 'TQB') {
    const hasFree = !summary || summary.free_rooms > 0;
    return hasFree
      ? { fill: '#BBD6EC', stroke: '#5A85AB', dot: '#19AB4F' }
      : { fill: '#CAD6E2', stroke: '#6B7E91', dot: '#64748B' };
  }
  if (GOVERNED_BUILDINGS.has(code)) {
    const hasFree = !summary || summary.free_rooms > 0;
    return hasFree
      ? { fill: '#B4DFC7', stroke: '#2F7D57', dot: '#19AB4F' }
      : { fill: '#E4C2BF', stroke: '#B35356', dot: '#C02135' };
  }
  if (summary && summary.total_rooms > 0) {
    if (summary.free_rooms > 0) {
      return { fill: '#CCE7D6', stroke: '#4E946C', dot: '#19AB4F' };
    }
    return { fill: '#E9CEC9', stroke: '#B86567', dot: '#C02135' };
  }
  if (isAcademic) {
    return { fill: '#DDD9D0', stroke: '#ABA497', dot: '#64748B' };
  }
  return { fill: '#E7E4DC', stroke: '#C4BEB2', dot: '#94A3B8' };
}

function makeSyntheticPolygon(lng: number, lat: number, dLng = 0.0002, dLat = 0.00014): number[][][] {
  return [
    [
      [lng - dLng, lat - dLat],
      [lng + dLng, lat - dLat],
      [lng + dLng, lat + dLat],
      [lng - dLng, lat + dLat],
      [lng - dLng, lat - dLat],
    ],
  ];
}

export function HustCampusMap({
  geoJson,
  buildings,
  selectedBuildingCode,
  onSelectBuilding,
  locale,
  relocationArcs = [],
  heightClass = 'h-[620px]',
}: HustCampusMapProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const mapRef = useRef<maplibregl.Map | null>(null);
  const managedMarkersRef = useRef<ManagedMarkerItem[]>([]);
  const staticMarkersRef = useRef<maplibregl.Marker[]>([]);
  const [mapReady, setMapReady] = useState(false);
  const [is3D, setIs3D] = useState(true);
  const [activeZone, setActiveZone] = useState<string>('all');

  const buildingIndex = useMemo(() => {
    const map = new Map<string, BuildingSummary>();
    for (const b of buildings) {
      map.set(b.code.toUpperCase(), b);
    }
    return map;
  }, [buildings]);

  const {
    buildingsFc,
    roadsFc,
    walkwaysFc,
    boundaryFc,
    courtyardsFc,
    waterFc,
    arcsFc,
    labelPoints,
    gatePoints,
    landmarkLabels,
  } = useMemo(() => {
    const bFeatures: AnyFeature[] = [];
    const roadFeatures: AnyFeature[] = [];
    const walkwayFeatures: AnyFeature[] = [];
    const boundFeatures: AnyFeature[] = [];
    const courtyardFeatures: AnyFeature[] = [];
    const waterFeatures: AnyFeature[] = [];
    const gates: Array<{ label: string; lng: number; lat: number }> = [];
    const landmarks: Array<{ label: string; lng: number; lat: number }> = [];
    const seenCodes = new Set<string>();
    const points: Array<{
      code: string;
      displayLabel: string;
      lng: number;
      lat: number;
      isAcademic: boolean;
      summary?: BuildingSummary;
    }> = [];

    if (geoJson?.features) {
      for (const f of geoJson.features) {
        const props = f.properties as Record<string, unknown>;
        const ftype = String(props.feature_type ?? props.feature_kind ?? props.kind ?? '');

        if (ftype === 'road' || ftype === 'street') {
          roadFeatures.push(f as AnyFeature);
        } else if (ftype === 'walkway') {
          walkwayFeatures.push(f as AnyFeature);
        } else if (ftype === 'campus_boundary') {
          boundFeatures.push(f as AnyFeature);
        } else if (ftype === 'courtyard') {
          courtyardFeatures.push(f as AnyFeature);
        } else if (ftype === 'landmark') {
          if (props.landmark_kind === 'water') {
            waterFeatures.push(f as AnyFeature);
          } else {
            courtyardFeatures.push(f as AnyFeature);
          }
        } else if (ftype === 'landmark_label' && f.geometry.type === 'Point') {
          const coords = f.geometry.coordinates as number[];
          if (Array.isArray(coords) && coords.length >= 2) {
            const label =
              locale === 'en'
                ? String(props.name_en ?? props.name_vi ?? '')
                : String(props.name_vi ?? props.name_en ?? '');
            if (label) {
              landmarks.push({ label, lng: Number(coords[0]), lat: Number(coords[1]) });
            }
          }
        } else if (ftype === 'gate' && f.geometry.type === 'Point') {
          const coords = f.geometry.coordinates as number[];
          if (Array.isArray(coords) && coords.length >= 2) {
            const labelText = formatGateLabel(
              typeof props.code === 'string' ? props.code : undefined,
              typeof props.name_vi === 'string' ? props.name_vi : undefined,
              typeof props.name_en === 'string' ? props.name_en : undefined,
              locale
            );
            if (labelText) {
              gates.push({
                label: labelText,
                lng: Number(coords[0]),
                lat: Number(coords[1]),
              });
            }
          }
        } else if (
          ftype === 'building' &&
          (f.geometry.type === 'Polygon' || f.geometry.type === 'MultiPolygon')
        ) {
          const code = String(props.code ?? '').toUpperCase();
          if (!code) continue;
          seenCodes.add(code);
          const summary = buildingIndex.get(code);
          const isAcademic = Boolean(props.is_academic ?? (summary && summary.total_rooms > 0));
          const heightM = Number(
            props.height_m ?? Math.max(7.6, Number(summary?.floors ?? props.floors ?? 4) * 3.8)
          );
          const baseHeightM = Number(props.base_height_m ?? 0);
          const isSelected = selectedBuildingCode?.toUpperCase() === code;
          const colors = buildingArchitecturalColors(code, summary, isAcademic, isSelected);

          bFeatures.push({
            type: 'Feature',
            id: code,
            properties: {
              ...props,
              code,
              height_m: heightM,
              base_height_m: baseHeightM,
              fill_color: colors.fill,
              stroke_color: colors.stroke,
              is_selected: isSelected ? 1 : 0,
            },
            geometry: f.geometry,
          });

          const rawDisplayLabel =
            typeof props.display_label === 'string' ? props.display_label.trim() : undefined;
          const displayLabel =
            rawDisplayLabel === ''
              ? ''
              : locale === 'en'
                ? formatBuildingMarkerLabel(code, 'en')
                : rawDisplayLabel ?? formatBuildingMarkerLabel(code, 'vi');
          const lat = Number(props.lat ?? summary?.lat ?? 0);
          const lng = Number(props.lng ?? summary?.lng ?? 0);
          if (lat && lng && displayLabel) {
            points.push({ code, displayLabel, lng, lat, isAcademic, summary });
          }
        }
      }
    }

    // Include any DB buildings missing from GeoJSON (excluding off-campus annexes without coords)
    for (const b of buildings) {
      const code = b.code.toUpperCase();
      if (!seenCodes.has(code) && b.lat && b.lng && b.lat > 21.0005 && b.lat < 21.009) {
        const isSelected = selectedBuildingCode?.toUpperCase() === code;
        const colors = buildingArchitecturalColors(code, b, true, isSelected);
        bFeatures.push({
          type: 'Feature',
          id: code,
          properties: {
            code,
            name_vi: b.name_vi,
            zone: b.zone,
            height_m: Math.max(7.6, (b.floors || 4) * 3.8),
            base_height_m: 0,
            fill_color: colors.fill,
            stroke_color: colors.stroke,
            is_selected: isSelected ? 1 : 0,
          },
          geometry: {
            type: 'Polygon',
            coordinates: makeSyntheticPolygon(b.lng, b.lat),
          },
        });
        points.push({
          code,
          displayLabel: formatBuildingMarkerLabel(code, locale),
          lng: b.lng,
          lat: b.lat,
          isAcademic: true,
          summary: b,
        });
      }
    }

    const arcFeatures: AnyFeature[] = relocationArcs.map((arc, idx) => ({
      type: 'Feature',
      id: idx,
      properties: {
        label: arc.label,
        crosses: arc.crossesRoad ? 1 : 0,
      },
      geometry: {
        type: 'LineString',
        coordinates: [
          [arc.fromLng, arc.fromLat],
          [arc.toLng, arc.toLat],
        ],
      },
    }));

    return {
      buildingsFc: { type: 'FeatureCollection', features: bFeatures } as AnyFeatureCollection,
      roadsFc: { type: 'FeatureCollection', features: roadFeatures } as AnyFeatureCollection,
      walkwaysFc: { type: 'FeatureCollection', features: walkwayFeatures } as AnyFeatureCollection,
      boundaryFc: { type: 'FeatureCollection', features: boundFeatures } as AnyFeatureCollection,
      courtyardsFc: { type: 'FeatureCollection', features: courtyardFeatures } as AnyFeatureCollection,
      waterFc: { type: 'FeatureCollection', features: waterFeatures } as AnyFeatureCollection,
      arcsFc: { type: 'FeatureCollection', features: arcFeatures } as AnyFeatureCollection,
      labelPoints: points,
      gatePoints: gates,
      landmarkLabels: landmarks,
    };
  }, [geoJson, buildings, buildingIndex, selectedBuildingCode, relocationArcs, locale]);

  // Greedy screen-space collision avoidance so building & gate badges never overlap
  const layoutManagedMarkers = useCallback(() => {
    const map = mapRef.current;
    if (!map) return;
    const zoom = map.getZoom();
    const placed: Array<{ x1: number; y1: number; x2: number; y2: number }> = [];
    const sorted = [...managedMarkersRef.current].sort((a, b) => b.priority - a.priority);

    for (const item of sorted) {
      if (zoom < item.minZoom) {
        item.el.style.visibility = 'hidden';
        item.el.style.pointerEvents = 'none';
        continue;
      }
      const pt = map.project([item.lng, item.lat]);
      const halfW = item.estWidth / 2 + 4;
      const halfH = item.estHeight / 2 + 3;
      const box = {
        x1: pt.x - halfW,
        y1: pt.y - halfH,
        x2: pt.x + halfW,
        y2: pt.y + halfH,
      };
      const collides = placed.some(
        (b) => !(box.x2 < b.x1 || box.x1 > b.x2 || box.y2 < b.y1 || box.y1 > b.y2)
      );
      if (collides) {
        item.el.style.visibility = 'hidden';
        item.el.style.pointerEvents = 'none';
      } else {
        placed.push(box);
        item.el.style.visibility = 'visible';
        item.el.style.pointerEvents = item.el.tagName === 'BUTTON' ? 'auto' : 'none';
      }
    }
  }, []);

  // Mount MapLibre GL JS once with 100% local light-mode architectural style (zero external tiles/glyphs)
  useEffect(() => {
    const container = containerRef.current;
    if (!container || mapRef.current) return;

    const map = new maplibregl.Map({
      container,
      center: DEFAULT_CENTER,
      zoom: DEFAULT_ZOOM,
      minZoom: 14.8,
      maxZoom: 19.2,
      pitch: DEFAULT_PITCH_3D,
      bearing: DEFAULT_BEARING,
      attributionControl: false,
      style: {
        version: 8,
        sources: {
          campusBoundary: { type: 'geojson', data: EMPTY_FC as never },
          courtyards: { type: 'geojson', data: EMPTY_FC as never },
          water: { type: 'geojson', data: EMPTY_FC as never },
          walkways: { type: 'geojson', data: EMPTY_FC as never },
          roads: { type: 'geojson', data: EMPTY_FC as never },
          buildings: { type: 'geojson', data: EMPTY_FC as never },
          relocationArcs: { type: 'geojson', data: EMPTY_FC as never },
        },
        layers: [
          {
            id: 'background',
            type: 'background',
            paint: { 'background-color': '#F4F5F7' },
          },
          {
            id: 'campus-land',
            type: 'fill',
            source: 'campusBoundary',
            paint: {
              'fill-color': '#FAF8F4',
              'fill-opacity': 0.96,
            },
          },
          {
            id: 'campus-border',
            type: 'line',
            source: 'campusBoundary',
            paint: {
              'line-color': '#D0D5DD',
              'line-width': 1.5,
            },
          },
          {
            id: 'courtyards-fill',
            type: 'fill',
            source: 'courtyards',
            paint: {
              'fill-color': [
                'match',
                ['get', 'green_kind'],
                'stadium',
                '#CFE3C9',
                'pitch',
                '#CFE3C9',
                'plaza',
                '#EFECE4',
                '#DCEAD7',
              ],
              'fill-opacity': 0.92,
            },
          },
          {
            id: 'courtyards-outline',
            type: 'line',
            source: 'courtyards',
            paint: {
              'line-color': [
                'match',
                ['get', 'green_kind'],
                'plaza',
                '#DCD7CB',
                '#B8D4B0',
              ],
              'line-width': 1,
            },
          },
          {
            id: 'water-fill',
            type: 'fill',
            source: 'water',
            paint: {
              'fill-color': '#AED6F1',
              'fill-opacity': 0.95,
            },
          },
          {
            id: 'water-outline',
            type: 'line',
            source: 'water',
            paint: {
              'line-color': '#7FB3D5',
              'line-width': 1.2,
            },
          },
          {
            id: 'walkways-line',
            type: 'line',
            source: 'walkways',
            paint: {
              'line-color': '#E5E1D8',
              'line-width': ['match', ['get', 'walkway_class'], 'main_avenue', 3, 1.5],
            },
            layout: { 'line-cap': 'round', 'line-join': 'round' },
          },
          {
            id: 'roads-casing',
            type: 'line',
            source: 'roads',
            paint: {
              'line-color': '#CFD6DF',
              'line-width': [
                'match',
                ['get', 'road_class'],
                'primary',
                12,
                'secondary',
                9.5,
                7.5,
              ],
            },
            layout: { 'line-cap': 'round', 'line-join': 'round' },
          },
          {
            id: 'roads-core',
            type: 'line',
            source: 'roads',
            paint: {
              'line-color': '#FFFFFF',
              'line-width': [
                'match',
                ['get', 'road_class'],
                'primary',
                9.2,
                'secondary',
                7,
                5.2,
              ],
            },
            layout: { 'line-cap': 'round', 'line-join': 'round' },
          },
          {
            id: 'buildings-fill',
            type: 'fill',
            source: 'buildings',
            paint: {
              'fill-color': ['get', 'fill_color'],
              'fill-opacity': 0.92,
            },
          },
          {
            id: 'buildings-outline',
            type: 'line',
            source: 'buildings',
            paint: {
              'line-color': ['get', 'stroke_color'],
              'line-width': ['case', ['==', ['get', 'is_selected'], 1], 2.6, 1.2],
            },
          },
          {
            id: 'buildings-extrusion',
            type: 'fill-extrusion',
            source: 'buildings',
            paint: {
              'fill-extrusion-color': ['get', 'fill_color'],
              'fill-extrusion-height': ['get', 'height_m'],
              'fill-extrusion-base': ['coalesce', ['get', 'base_height_m'], 0],
              'fill-extrusion-opacity': 0.94,
              'fill-extrusion-vertical-gradient': true,
            },
          },
          {
            id: 'relocation-arcs-line',
            type: 'line',
            source: 'relocationArcs',
            paint: {
              'line-color': ['case', ['==', ['get', 'crosses'], 1], '#D97706', '#C02135'],
              'line-width': 2.5,
              'line-dasharray': [3, 2],
            },
          },
        ],
      },
    });

    map.addControl(
      new maplibregl.NavigationControl({ showCompass: true, visualizePitch: true }),
      'bottom-right'
    );

    map.on('load', () => {
      map.setLight({
        anchor: 'viewport',
        color: '#ffffff',
        intensity: 0.42,
        position: [1.25, 210, 35],
      });
      map.resize();
      setMapReady(true);
    });

    const ro = new ResizeObserver(() => {
      map.resize();
    });
    ro.observe(container);

    const clickHandler = (e: maplibregl.MapLayerMouseEvent) => {
      const code = e.features?.[0]?.properties?.code;
      if (typeof code === 'string' && code) {
        onSelectBuilding(code);
      }
    };

    map.on('click', 'buildings-fill', clickHandler);
    map.on('click', 'buildings-extrusion', clickHandler);
    map.on('mouseenter', 'buildings-extrusion', () => {
      map.getCanvas().style.cursor = 'pointer';
    });
    map.on('mouseleave', 'buildings-extrusion', () => {
      map.getCanvas().style.cursor = '';
    });
    map.on('mouseenter', 'buildings-fill', () => {
      map.getCanvas().style.cursor = 'pointer';
    });
    map.on('mouseleave', 'buildings-fill', () => {
      map.getCanvas().style.cursor = '';
    });

    mapRef.current = map;
    return () => {
      ro.disconnect();
      for (const item of managedMarkersRef.current) item.marker.remove();
      for (const m of staticMarkersRef.current) m.remove();
      managedMarkersRef.current = [];
      staticMarkersRef.current = [];
      map.remove();
      mapRef.current = null;
      setMapReady(false);
    };
  }, []);

  useEffect(() => {
    const map = mapRef.current;
    if (!map || !mapReady) return;
    map.setLayoutProperty('buildings-extrusion', 'visibility', is3D ? 'visible' : 'none');
    map.easeTo({ pitch: is3D ? DEFAULT_PITCH_3D : 0, duration: 280 });
  }, [is3D, mapReady]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map || !mapReady) return;

    const setSrc = (id: string, data: AnyFeatureCollection) => {
      const src = map.getSource(id) as maplibregl.GeoJSONSource | undefined;
      src?.setData(data as never);
    };
    setSrc('campusBoundary', boundaryFc);
    setSrc('courtyards', courtyardsFc);
    setSrc('water', waterFc);
    setSrc('walkways', walkwaysFc);
    setSrc('roads', roadsFc);
    setSrc('buildings', buildingsFc);
    setSrc('relocationArcs', arcsFc);

    for (const m of staticMarkersRef.current) m.remove();
    staticMarkersRef.current = [];
    for (const item of managedMarkersRef.current) item.marker.remove();
    managedMarkersRef.current = [];

    // Street name pills (always perimeter-anchored)
    for (const st of STREET_LABELS) {
      const el = document.createElement('div');
      el.className = 'bk-map-street-label';
      el.textContent = locale === 'vi' ? st.nameVi : st.nameEn;
      staticMarkersRef.current.push(
        new maplibregl.Marker({ element: el, anchor: 'center' })
          .setLngLat([st.lng, st.lat])
          .addTo(map)
      );
    }

    const nextManaged: ManagedMarkerItem[] = [];

    // Exact 4 real HUST gates strictly from GeoJSON
    for (const g of gatePoints) {
      const el = document.createElement('div');
      el.className = 'bk-map-gate-label';
      el.textContent = g.label;
      const marker = new maplibregl.Marker({ element: el, anchor: 'center' })
        .setLngLat([g.lng, g.lat])
        .addTo(map);
      nextManaged.push({
        marker,
        el,
        lng: g.lng,
        lat: g.lat,
        priority: 850,
        minZoom: 15.2,
        estWidth: Math.max(76, g.label.length * 6 + 16),
        estHeight: 20,
      });
    }

    // Campus landmark labels (lake, fountain, stadium, squares)
    for (const lm of landmarkLabels) {
      const el = document.createElement('div');
      el.className = 'bk-map-landmark-label';
      el.textContent = lm.label;
      const marker = new maplibregl.Marker({ element: el, anchor: 'center' })
        .setLngLat([lm.lng, lm.lat])
        .addTo(map);
      nextManaged.push({
        marker,
        el,
        lng: lm.lng,
        lat: lm.lat,
        priority: 300,
        minZoom: 15.6,
        estWidth: Math.max(54, lm.label.length * 5.6 + 12),
        estHeight: 18,
      });
    }

    // Building badges with priority-based collision avoidance
    for (const pt of labelPoints) {
      const b = pt.summary;
      const isSel = selectedBuildingCode?.toUpperCase() === pt.code;
      const colors = buildingArchitecturalColors(pt.code, b, pt.isAcademic, isSel);
      const text =
        b && b.total_rooms > 0 ? `${pt.displayLabel} · ${b.free_rooms}` : pt.displayLabel;

      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = `bk-map-pin ${isSel ? 'is-selected' : ''} ${
        b && (b.critical_incidents ?? 0) > 0 ? 'bk-map-pin-incident' : ''
      }`;
      btn.setAttribute(
        'aria-label',
        b
          ? locale === 'vi'
            ? `${pt.displayLabel} (${b.free_rooms}/${b.total_rooms} phòng trống)`
            : `${pt.displayLabel} (${b.free_rooms}/${b.total_rooms} free)`
          : pt.displayLabel
      );

      if (b && b.total_rooms > 0) {
        const dot = document.createElement('span');
        dot.className = 'bk-map-pin-dot';
        dot.style.background = colors.dot;
        btn.appendChild(dot);
      }

      const labelSpan = document.createElement('span');
      labelSpan.textContent = text;
      btn.appendChild(labelSpan);

      btn.addEventListener('click', (e) => {
        e.stopPropagation();
        onSelectBuilding(pt.code);
      });

      const marker = new maplibregl.Marker({ element: btn, anchor: 'center' })
        .setLngLat([pt.lng, pt.lat])
        .addTo(map);

      const priority = isSel
        ? 1000
        : MAJOR_ACADEMIC_CODES.has(pt.code)
          ? 700
          : SECONDARY_ACADEMIC_CODES.has(pt.code)
            ? 500
            : pt.isAcademic
              ? 400
              : 150;
      const minZoom = isSel
        ? 14.5
        : MAJOR_ACADEMIC_CODES.has(pt.code)
          ? 15.0
          : SECONDARY_ACADEMIC_CODES.has(pt.code)
            ? 16.0
            : pt.isAcademic
              ? 16.4
              : 17.0;

      nextManaged.push({
        marker,
        el: btn,
        lng: pt.lng,
        lat: pt.lat,
        priority,
        minZoom,
        estWidth: Math.max(36, text.length * 6.5 + (b && b.total_rooms > 0 ? 22 : 14)),
        estHeight: 22,
      });
    }

    managedMarkersRef.current = nextManaged;
    layoutManagedMarkers();

    const onViewportChange = () => layoutManagedMarkers();
    map.on('move', onViewportChange);
    map.on('zoom', onViewportChange);

    return () => {
      map.off('move', onViewportChange);
      map.off('zoom', onViewportChange);
    };
  }, [
    mapReady,
    buildingsFc,
    roadsFc,
    walkwaysFc,
    boundaryFc,
    courtyardsFc,
    waterFc,
    arcsFc,
    labelPoints,
    gatePoints,
    landmarkLabels,
    selectedBuildingCode,
    locale,
    onSelectBuilding,
    layoutManagedMarkers,
  ]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map || !mapReady || !selectedBuildingCode) return;
    const b = buildingIndex.get(selectedBuildingCode.toUpperCase());
    if (b?.lng && b?.lat) {
      map.flyTo({ center: [b.lng, b.lat], zoom: Math.max(map.getZoom(), 17.1), duration: 420 });
    }
  }, [selectedBuildingCode, buildingIndex, mapReady]);

  const handleZoneFly = (zoneId: string) => {
    setActiveZone(zoneId);
    const z = HUST_ZONES.find((item) => item.id === zoneId);
    if (z && mapRef.current) {
      mapRef.current.flyTo({
        center: z.center,
        zoom: z.zoom,
        bearing: DEFAULT_BEARING,
        pitch: is3D ? DEFAULT_PITCH_3D : 0,
        duration: 450,
      });
    }
  };

  const handleResetView = () => {
    setActiveZone('all');
    if (mapRef.current) {
      mapRef.current.flyTo({
        center: DEFAULT_CENTER,
        zoom: DEFAULT_ZOOM,
        bearing: DEFAULT_BEARING,
        pitch: is3D ? DEFAULT_PITCH_3D : 0,
        duration: 450,
      });
    }
  };

  return (
    <div className={`bk-map-shell ${heightClass}`}>
      <div ref={containerRef} className="absolute inset-0 w-full h-full" />

      {/* Top-Left Zone Chips */}
      <div
        className="absolute top-3 left-3 z-10 flex flex-wrap items-center gap-1 max-w-[calc(100%-170px)] p-1.5 rounded-[8px]"
        style={{
          background: 'rgba(255, 255, 255, 0.94)',
          border: '1px solid var(--border-subtle)',
          boxShadow: 'var(--shadow-sm)',
        }}
      >
        {HUST_ZONES.map((z) => (
          <button
            key={z.id}
            type="button"
            onClick={() => handleZoneFly(z.id)}
            aria-pressed={activeZone === z.id}
            className="bk-chip"
            style={{ minHeight: '26px', padding: '2px 9px' }}
          >
            {locale === 'vi' ? z.labelVi : z.labelEn}
          </button>
        ))}
      </div>

      {/* Top-Right 3D / 2D Toggle & Reset View */}
      <div
        className="absolute top-3 right-3 z-10 flex items-center gap-1 p-1 rounded-[8px]"
        style={{
          background: 'rgba(255, 255, 255, 0.94)',
          border: '1px solid var(--border-subtle)',
          boxShadow: 'var(--shadow-sm)',
        }}
      >
        <button
          type="button"
          onClick={() => setIs3D((v) => !v)}
          className={`bk-btn bk-btn-sm ${is3D ? 'bk-btn-soft' : 'bk-btn-ghost'}`}
          title={locale === 'vi' ? 'Chuyển góc nhìn 3D / 2D' : 'Toggle 3D / 2D view'}
        >
          {is3D ? <Box className="w-3.5 h-3.5" /> : <Layers className="w-3.5 h-3.5" />}
          <span>{is3D ? '3D' : '2D'}</span>
        </button>
        <button
          type="button"
          onClick={handleResetView}
          className="bk-btn bk-btn-ghost bk-btn-sm"
          aria-label={locale === 'vi' ? 'Đặt lại góc nhìn' : 'Reset view'}
          title={locale === 'vi' ? 'Đặt lại góc nhìn' : 'Reset view'}
        >
          <LocateFixed className="w-3.5 h-3.5" />
          <span className="hidden sm:inline">
            {locale === 'vi' ? 'Đặt lại' : 'Reset'}
          </span>
        </button>
      </div>

      {/* Bottom-Left Architectural Legend */}
      <div
        className="absolute bottom-3 left-3 z-10 flex flex-wrap items-center gap-x-3 gap-y-1 max-w-[calc(100%-56px)] px-3 py-1.5 rounded-[8px] text-[11.5px]"
        style={{
          background: 'rgba(255, 255, 255, 0.94)',
          border: '1px solid var(--border-subtle)',
          boxShadow: 'var(--shadow-sm)',
        }}
      >
        <span className="inline-flex items-center gap-1.5 font-semibold" style={{ color: 'var(--text-primary)' }}>
          <Compass className="w-3.5 h-3.5" style={{ color: 'var(--action-accent)' }} />
          {locale === 'vi' ? 'Bản đồ ĐHBK Hà Nội' : 'HUST Campus Map'}
        </span>
        <span className="inline-flex items-center gap-1">
          <span className="w-2.5 h-2.5 rounded-[2px]" style={{ background: '#CCE7D6', border: '1px solid #4E946C' }} />
          <span>{locale === 'vi' ? 'Có phòng trống' : 'Rooms free'}</span>
        </span>
        <span className="inline-flex items-center gap-1">
          <span className="w-2.5 h-2.5 rounded-[2px]" style={{ background: '#E9CEC9', border: '1px solid #B86567' }} />
          <span>{locale === 'vi' ? 'Đang sử dụng' : 'Occupied'}</span>
        </span>
        <span className="inline-flex items-center gap-1">
          <span className="w-2.5 h-2.5 rounded-[2px]" style={{ background: '#BBD6EC', border: '1px solid #5A85AB' }} />
          <span>{locale === 'vi' ? 'Thư viện TQB' : 'Ta Quang Buu Library'}</span>
        </span>
        <span className="inline-flex items-center gap-1">
          <span className="w-2.5 h-2.5 rounded-[2px]" style={{ background: '#C02135' }} />
          <span>{locale === 'vi' ? 'Đang chọn' : 'Selected'}</span>
        </span>
      </div>
    </div>
  );
}
