import { describe, it, expect } from 'vitest'
import { isValidIdentityPart, parseStudentId } from './studentId'

describe('isValidIdentityPart', () => {
  it('1 이상의 정수만 허용', () => {
    expect(isValidIdentityPart(1)).toBe(true)
    expect(isValidIdentityPart(35)).toBe(true)
  })

  it('0과 음수는 거부 — DB CHECK 제약에 걸린다', () => {
    expect(isValidIdentityPart(0)).toBe(false)
    expect(isValidIdentityPart(-1)).toBe(false)
  })

  it('소수는 거부 — 백엔드에서 i64로 역직렬화되지 않는다', () => {
    expect(isValidIdentityPart(1.5)).toBe(false)
  })

  it('숫자가 아닌 값은 거부', () => {
    expect(isValidIdentityPart('1')).toBe(false)
    expect(isValidIdentityPart(null)).toBe(false)
    expect(isValidIdentityPart(undefined)).toBe(false)
    expect(isValidIdentityPart(NaN)).toBe(false)
  })
})

describe('parseStudentId', () => {
  it('4자리 ABCC', () => {
    expect(parseStudentId('1234')).toEqual({grade: 1, classNum: 2, number: 34})
  })

  it('5자리 ABBCC', () => {
    expect(parseStudentId('11203')).toEqual({grade: 1, classNum: 12, number: 3})
  })

  it('6자리 ABBCCC', () => {
    expect(parseStudentId('112003')).toEqual({grade: 1, classNum: 12, number: 3})
  })

  it('숫자가 아닌 문자는 버리고 자릿수로 판단', () => {
    expect(parseStudentId(' 1234 ')).toEqual({grade: 1, classNum: 2, number: 34})
    expect(parseStudentId('1-1203')).toEqual({grade: 1, classNum: 12, number: 3})
  })

  it('구분자로 나눈 세 덩어리는 그대로 학년·반·번호다', () => {
    // 자릿수로만 나누면 3학년 1반 27번이 되어 다른 학생을 덮었다(2026-12-27 감사).
    expect(parseStudentId('3-12-7')).toEqual({grade: 3, classNum: 12, number: 7})
    expect(parseStudentId('3학년 12반 7번')).toEqual({grade: 3, classNum: 12, number: 7})
    expect(parseStudentId('1-10-5')).toEqual({grade: 1, classNum: 10, number: 5})
    expect(parseStudentId('1-1-5')).toEqual({grade: 1, classNum: 1, number: 5})
    // 자릿수 규칙과 같은 답이 나오던 표기는 그대로다
    expect(parseStudentId('1-2-34')).toEqual({grade: 1, classNum: 2, number: 34})
    expect(parseStudentId('1-12-003')).toEqual({grade: 1, classNum: 12, number: 3})
  })

  it('세 덩어리라도 자릿수 상한을 넘으면 null — 날짜·긴 수를 학생으로 받지 않는다', () => {
    expect(parseStudentId('2026-12-27')).toBeNull()
    expect(parseStudentId('2026. 12. 27.')).toBeNull()
    expect(parseStudentId('10203 (2026 1)')).toBeNull()
    expect(parseStudentId('1-2-99999999999999999999')).toBeNull()
    expect(parseStudentId('12-3-4')).toBeNull()
    expect(parseStudentId('1-123-4')).toBeNull()
    expect(parseStudentId('1-2-1234')).toBeNull()
  })

  it('숫자로 들어와도 처리', () => {
    expect(parseStudentId(1234)).toEqual({grade: 1, classNum: 2, number: 34})
  })

  it('지원하지 않는 자릿수는 null', () => {
    expect(parseStudentId('123')).toBeNull()
    expect(parseStudentId('1234567')).toBeNull()
    expect(parseStudentId('')).toBeNull()
    expect(parseStudentId(null)).toBeNull()
    expect(parseStudentId('없음')).toBeNull()
  })

  it("'0101'은 파싱은 되지만 학년 0을 만든다 — 값 판정은 별도", () => {
    // 자릿수만 보므로 여기서는 통과한다. 임포트에서 빠지는 이유는
    // isValidIdentityPart이 0을 거부하기 때문이다.
    const p = parseStudentId('0101')
    expect(p).toEqual({grade: 0, classNum: 1, number: 1})
    expect(isValidIdentityPart(p!.grade)).toBe(false)
  })
})

describe('parseStudentId: 다른 숫자가 섞인 값', () => {
  it.each([
    ['1203', 1, 2, 3], ['10203 홍길동', 1, 2, 3], ['3-1207', 3, 12, 7], ['1학년 1203번', 1, 12, 3], ['2학년 0315번', 2, 3, 15],
    ['1-1203', 1, 12, 3], ['312-07', 3, 12, 7], ['12-03', 1, 2, 3], ['1-203', 1, 2, 3], ['10,203', 1, 2, 3],
    ['112,003', 1, 12, 3], ['10,203 홍길동', 1, 2, 3], ['1학년2반 03번', 1, 2, 3], ['3학년 12반 7번', 3, 12, 7],
    ['3·12·7', 3, 12, 7], ['1학년 2반 (3번)', 1, 2, 3], ['제1학년 2반 3번', 1, 2, 3],
  ])('정상 표기 %s', (v, grade, classNum, number) => {
    expect(parseStudentId(v)).toEqual({grade, classNum, number})
  })
  it.each(['10203 홍길동2', '홍길동2 1203', '10203.0', '10203-1', '1학년 10203', '1반10203', '26-1203', '1-2-3 홍길동2',
    '3-12 홍길동7', '12-003', '12-03-1-1', '10203,5', '1203,1', '홍 1203,2'])('모호한 %s는 읽지 않는다', v => {
    expect(parseStudentId(v)).toBeNull()
  })
})
