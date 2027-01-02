import {describe,it,expect} from 'vitest';
import {jobError,rowError} from './bridge';
// Round 1.0.31 B: English worker messages become Vietnamese text in both the alert (jobError) and the queue row (rowError), for every job kind.
const AUDIO='Đoạn này đọc ra toàn im lặng. Hãy sửa chữ của đoạn (bỏ ký hiệu lạ) rồi tạo lại.';
const VOICE='Không tìm thấy tệp âm thanh mẫu của giọng nhân bản này: tệp đã bị chuyển hoặc xóa. Hãy thêm lại giọng từ một tệp mẫu.';
const MEDIA='Không tìm thấy tệp âm thanh hoặc video đã chọn: tệp đã bị chuyển hoặc xóa. Hãy chọn lại tệp rồi thử lại.';
const SAMPLE='Không đọc được tiếng trong tệp mẫu của giọng này: tệp bị hỏng hoặc không có âm thanh. Hãy thêm lại giọng từ một tệp khác.';
const GONE='Giọng của đoạn này đã bị xóa. Hãy chọn giọng khác rồi tạo lại.';
const TEXT='Đoạn này trống hoặc dài quá 100.000 ký tự. Hãy nhập nội dung hoặc chia đoạn ngắn hơn rồi tạo lại.';
const CASES:[string,string][]=[
 ['INVALID_AUDIO: Engine returned empty, silent or non-finite audio.',AUDIO],['INVALID_AUDIO',AUDIO],
 ['INPUT_MISSING: Reference voice file is missing.',VOICE],['ASSET_NOT_FOUND',VOICE],
 ['SAMPLE_UNREADABLE: no sound could be read from the voice sample',SAMPLE],["WORKER_ERROR: LibsndfileError: Error opening 'C:\\\\data\\\\assets\\\\ab.m4a': Format not recognised.",SAMPLE],
 ["ValueError: Voice 'aa1-2' not found. Available: ['Adam', 'Trúc Ly']",GONE],
 ['INPUT_MISSING: Input audio/video is missing.',MEDIA],['INPUT_MISSING: The selected media file no longer exists.',MEDIA],
 ['INVALID_TEXT: Supply non-empty text, at most 100,000 characters per segment.',TEXT]];
describe('worker error messages',()=>{
 for(const kind of ['tts','stt','render','separate','clone_preview','model_download'])for(const [error,text] of CASES)
  it(`maps ${error} for a ${kind} job`,()=>{expect(jobError(error,kind)).toBe(text);expect(rowError(error,kind)).toBe(text);});
 it('keeps a Vietnamese INVALID_TEXT message without its code',()=>{
  for(const kind of ['voice_fit','tts'])expect(rowError('SAMPLE_NOT_MADE: the sound of a voice sample could not be written',kind)).toBe('Chưa lấy được tiếng từ bản thu. Hãy xem ổ đĩa còn chỗ không rồi thử lại. Nếu vẫn lỗi, hãy cài lại Vang.');
  expect(jobError('VOICE_BUSY')).toBe('Giọng này đang được dùng trong Hàng đợi nên chưa sửa hay xóa được. Chờ đọc xong, hoặc mở Hàng đợi và hủy các việc đang chờ; việc đã hủy vẫn thử lại được sau đó.');
  expect(jobError('FILE_IN_USE')).toBe('Không ghi đè được tệp này: tệp đang mở trong chương trình khác hoặc chỉ cho đọc. Hãy đóng chương trình đó rồi lưu lại, hoặc chọn tên khác.');
  expect(jobError('INVALID_TEXT: Khoảng nghỉ phải từ 0,05 đến 10 giây.')).toBe('Khoảng nghỉ phải từ 0,05 đến 10 giây.');
  expect(rowError('INVALID_TEXT: Khoảng nghỉ phải từ 0,05 đến 10 giây.','tts')).toBe('Khoảng nghỉ phải từ 0,05 đến 10 giây.');
 });
 it('leaves other English errors as they are',()=>{
  expect(rowError('INVALID_MEDIA: Audio duration is unavailable.','separate')).toBe('INVALID_MEDIA: Audio duration is unavailable.');
  expect(rowError('WORKER_ERROR: RuntimeError: boom','tts')).toBe('WORKER_ERROR: RuntimeError: boom');
 });
});