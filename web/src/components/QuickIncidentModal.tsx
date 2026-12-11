import { useEffect, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { ModalDialog } from './ui/ModalDialog';
import { useToast } from './ui/ToastProvider';
import { api } from '@/lib/api';
import { HUST_EQUIPMENT_CATEGORIES, localizeApiError } from '@/lib/hust';
import type { Locale } from '@/lib/i18n';

interface QuickIncidentModalProps {
  locale: Locale;
  open: boolean;
  onClose: () => void;
  initialRoomCode?: string;
  initialQrToken?: string;
}

export function QuickIncidentModal({
  locale,
  open,
  onClose,
  initialRoomCode = '',
  initialQrToken = '',
}: QuickIncidentModalProps) {
  const queryClient = useQueryClient();
  const { pushToast } = useToast();

  const [roomCode, setRoomCode] = useState(initialRoomCode);
  const [category, setCategory] = useState<string>('projector');
  const [severity, setSeverity] = useState<string>('medium');
  const [description, setDescription] = useState('');

  useEffect(() => {
    if (open) {
      setRoomCode(initialRoomCode);
      setCategory('projector');
      setSeverity('medium');
      setDescription('');
    }
  }, [open, initialRoomCode]);

  const createMutation = useMutation({
    mutationFn: () => {
      const code = roomCode.trim().toUpperCase();
      const cat = HUST_EQUIPMENT_CATEGORIES.find((c) => c.code === category);
      const catLabel = locale === 'vi' ? (cat?.labelVi ?? category) : (cat?.labelEn ?? category);
      const cleanDesc = description.trim();
      const derivedTitle =
        cleanDesc.length <= 80 ? cleanDesc : `${catLabel} — ${code}`;
      return api.createIncident({
        room_code: code,
        category,
        severity,
        title: derivedTitle,
        description: cleanDesc,
        qr_token: initialQrToken || undefined,
      });
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['incidents'] });
      void queryClient.invalidateQueries({ queryKey: ['availability'] });
      void queryClient.invalidateQueries({ queryKey: ['buildings'] });
      void queryClient.invalidateQueries({ queryKey: ['campus-geojson'] });
      const incident = res.incident;
      const message = incident
        ? res.merged_duplicate
          ? locale === 'vi'
            ? `Đã gộp vào phiếu ${incident.ticket_code} (${incident.duplicate_count} lượt báo)`
            : `Merged into ticket ${incident.ticket_code} (${incident.duplicate_count} reports)`
          : locale === 'vi'
            ? `Đã gửi phiếu ${incident.ticket_code} tại ${incident.room_code}`
            : `Submitted ticket ${incident.ticket_code} for ${incident.room_code}`
        : locale === 'vi'
          ? 'Đã tiếp nhận báo cáo.'
          : 'Your report was received.';
      pushToast('success', message);
      onClose();
    },
    onError: (err) => {
      pushToast(
        'error',
        locale === 'vi' ? 'Không thể gửi phiếu báo hỏng' : 'Could not submit report',
        localizeApiError(err, locale)
      );
    },
  });

  const canSubmit =
    roomCode.trim().length > 0 && description.trim().length >= 3 && !createMutation.isPending;

  return (
    <ModalDialog
      open={open}
      onClose={onClose}
      locale={locale}
      title={locale === 'vi' ? 'Báo hỏng cơ sở vật chất' : 'Report equipment issue'}
      footer={
        <>
          <button type="button" onClick={onClose} className="bk-btn">
            {locale === 'vi' ? 'Hủy' : 'Cancel'}
          </button>
          <button
            type="button"
            disabled={!canSubmit}
            onClick={() => createMutation.mutate()}
            className="bk-btn bk-btn-primary"
          >
            {createMutation.isPending
              ? locale === 'vi'
                ? 'Đang gửi…'
                : 'Submitting…'
              : locale === 'vi'
                ? 'Gửi báo hỏng'
                : 'Submit report'}
          </button>
        </>
      }
    >
      <div className="space-y-3.5">
        <label className="block">
          <span className="block text-[12.5px] font-semibold mb-1">
            {locale === 'vi' ? 'Phòng *' : 'Room *'}
          </span>
          <input
            type="text"
            value={roomCode}
            onChange={(e) => setRoomCode(e.target.value)}
            placeholder={locale === 'vi' ? 'VD: C7-204, D5-201, B1-405' : 'e.g. C7-204, D5-201, B1-405'}
            className="bk-input bk-num"
          />
        </label>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <label className="block">
            <span className="block text-[12.5px] font-semibold mb-1">
              {locale === 'vi' ? 'Thiết bị / Hạng mục' : 'Equipment / Category'}
            </span>
            <select value={category} onChange={(e) => setCategory(e.target.value)} className="bk-select">
              {HUST_EQUIPMENT_CATEGORIES.map((cat) => (
                <option key={cat.code} value={cat.code}>
                  {locale === 'vi' ? cat.labelVi : cat.labelEn}
                </option>
              ))}
            </select>
          </label>

          <label className="block">
            <span className="block text-[12.5px] font-semibold mb-1">
              {locale === 'vi' ? 'Mức độ' : 'Severity'}
            </span>
            <select value={severity} onChange={(e) => setSeverity(e.target.value)} className="bk-select">
              <option value="low">{locale === 'vi' ? 'Thấp' : 'Low'}</option>
              <option value="medium">{locale === 'vi' ? 'Trung bình' : 'Medium'}</option>
              <option value="high">{locale === 'vi' ? 'Cao' : 'High'}</option>
              <option value="critical">{locale === 'vi' ? 'Khẩn cấp' : 'Urgent'}</option>
            </select>
          </label>
        </div>

        <label className="block">
          <span className="block text-[12.5px] font-semibold mb-1">
            {locale === 'vi' ? 'Mô tả chi tiết *' : 'Description *'}
          </span>
          <textarea
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            placeholder={
              locale === 'vi'
                ? 'Mô tả ngắn gọn tình trạng thiết bị gặp sự cố…'
                : 'Briefly describe the equipment issue…'
            }
            className="bk-textarea"
            style={{ minHeight: '96px' }}
          />
        </label>
      </div>
    </ModalDialog>
  );
}
