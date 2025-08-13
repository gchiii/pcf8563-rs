//! All date and time-related functions will be defined here.
//!
//! Reading and setting single elements (seconds, hours, months) will NOT be implemented
//! following the recommendations in the NXP datasheet to set and read all the seven date and time registers in one go.
//!
//! TO DO: As the chip may be used for devices that are clocks only, without the calendar function
//! a convenient set_time() function could be added (sets only seconds, minutes and hours)

use core::convert::{TryFrom, TryInto};

use super::{decode_bcd, encode_bcd, hal, BitFlags, Error, Register, DEVICE_ADDRESS, PCF8563};
// use hal::blocking::i2c::{Write, WriteRead};
use hal::i2c::{I2c};
use rtcc::{DateTimeAccess, Datelike, Hours, NaiveDate, NaiveDateTime, NaiveTime, Rtcc, Timelike};

/// Container to hold date and time components.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DateTime {
    /// Year [0-99].
    pub year: u8,
    /// Month [1-12]
    pub month: u8,
    /// Weekday [0-6].
    pub weekday: u8,
    /// Days [1-31].
    pub day: u8,
    /// Hours [0-23].
    pub hours: u8,
    /// Minutes [0-59].
    pub minutes: u8,
    /// Seconds [0-59].
    pub seconds: u8,
}

impl From<NaiveDateTime> for DateTime {
    fn from(value: NaiveDateTime) -> Self {
        let date = value.date();
        let time = value.time();
        Self {
            year: (date.year() - 2000) as u8,
            month: date.month() as u8,
            weekday: date.weekday().num_days_from_sunday() as u8,
            day: date.day() as u8,
            hours: time.hour() as u8,
            minutes: time.minute() as u8,
            seconds: time.second() as u8,
        }
    }
}
impl From<&NaiveDateTime> for DateTime {
    fn from(value: &NaiveDateTime) -> Self {
        let date = value.date();
        let time = value.time();
        Self {
            year: (date.year() - 2000) as u8,
            month: date.month() as u8,
            weekday: date.weekday().num_days_from_sunday() as u8,
            day: date.day() as u8,
            hours: time.hour() as u8,
            minutes: time.minute() as u8,
            seconds: time.second() as u8,
        }
    }
}

impl TryFrom<DateTime> for NaiveDateTime 
{
    type Error = Error<()>;

    fn try_from(value: DateTime) -> Result<Self, Self::Error> {
        let date = NaiveDate::from_ymd_opt(2000 + value.year as i32, value.month.into(), value.day.into()).ok_or(Error::InvalidInputData)?;
        let time = NaiveTime::from_hms_opt(value.hours.into(), value.minutes.into(), value.seconds.into()).ok_or(Error::InvalidInputData)?;
        Ok(NaiveDateTime::new(date, time))
    }
}
/// Container to hold time components only (for clock applications without calendar functions).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Time {
    /// Hours [0-23]
    pub hours: u8,
    /// Minutes [0-59]
    pub minutes: u8,
    /// Seconds [0-59]
    pub seconds: u8,
}

impl<I2C, E> PCF8563<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Read date and time all at once.
    pub fn get_datetime(&mut self) -> Result<DateTime, Error<E>> {
        let mut data = [0; 7];
        self.i2c
            .write_read(DEVICE_ADDRESS, &[Register::VL_SECONDS], &mut data)
            .map_err(Error::I2C)?;
        Ok(DateTime {
            year: decode_bcd(data[6]),
            month: decode_bcd(data[5] & 0x1f),
            weekday: decode_bcd(data[4] & 0x07),
            day: decode_bcd(data[3] & 0x3f),
            hours: decode_bcd(data[2] & 0x3f),
            minutes: decode_bcd(data[1] & 0x7f),
            seconds: decode_bcd(data[0]),
        })
    }

    /// Set date and time all at once.
    ///
    /// Will return an 'Error::InvalidInputData' if any of the parameters is out of range.
    pub fn set_datetime(&mut self, datetime: &DateTime) -> Result<(), Error<E>> {
        if datetime.year > 99
            || datetime.month < 1
            || datetime.month > 12
            || datetime.weekday > 6
            || datetime.day < 1
            || datetime.month > 31
            || datetime.hours > 23
            || datetime.minutes > 59
            || datetime.seconds > 59
        {
            return Err(Error::InvalidInputData);
        }
        let payload = [
            Register::VL_SECONDS, //first register
            encode_bcd(datetime.seconds),
            encode_bcd(datetime.minutes),
            encode_bcd(datetime.hours),
            encode_bcd(datetime.day),
            encode_bcd(datetime.weekday),
            encode_bcd(datetime.month), //century bit set to 0
            encode_bcd(datetime.year),
        ];
        self.i2c.write(DEVICE_ADDRESS, &payload).map_err(Error::I2C)
    }

    /// Set only the time, date remains unchanged.
    ///
    /// Will return an 'Error::InvalidInputData' if any of the parameters is out of range.
    pub fn set_time(&mut self, datetime: &Time) -> Result<(), Error<E>> {
        if datetime.hours > 23 || datetime.minutes > 59 || datetime.seconds > 59 {
            return Err(Error::InvalidInputData);
        }
        let payload = [
            Register::VL_SECONDS, //first register
            encode_bcd(datetime.seconds),
            encode_bcd(datetime.minutes),
            encode_bcd(datetime.hours),
        ];
        self.i2c.write(DEVICE_ADDRESS, &payload).map_err(Error::I2C)
    }

    /// Read the century flag (0: century N, 1: century N+1).
    pub fn get_century_flag(&mut self) -> Result<u8, Error<E>> {
        let flag = self.is_register_bit_flag_high(Register::CENTURY_MONTHS, BitFlags::C)?;
        if flag {
            Ok(1)
        } else {
            Ok(0)
        }
    }

    /// Set the century flag (0: century N, 1: century N+1).
    pub fn set_century_flag(&mut self, century: u8) -> Result<(), Error<E>> {
        match century {
            0 => self.clear_register_bit_flag(Register::CENTURY_MONTHS, BitFlags::C),
            1 => self.set_register_bit_flag(Register::CENTURY_MONTHS, BitFlags::C),
            _ => Err(Error::InvalidInputData),
        }
    }
}

impl<I2C, E> DateTimeAccess for PCF8563<I2C>
where
    I2C: I2c<Error = E>,
{
    type Error = Error<E>;

    fn datetime(&mut self) -> Result<rtcc::NaiveDateTime, Self::Error> {
        let dt = self.get_datetime()?;
        dt.try_into(). map_err(|_e| Error::InvalidInputData)
    }

    fn set_datetime(&mut self, datetime: &NaiveDateTime) -> Result<(), Self::Error> {
        let dt: DateTime = datetime.into();
        self.set_datetime(&dt)
    }
}

impl<I2C, E> Rtcc for PCF8563<I2C>
where
    I2C: I2c<Error = E>,
{
    fn seconds(&mut self) -> Result<u8, Self::Error> {
        let input = self.read_register(Register::VL_SECONDS)?;
        Ok(decode_bcd(input))
    }

    fn minutes(&mut self) -> Result<u8, Self::Error> {
        let input = self.read_register(Register::MINUTES)?;
        Ok(decode_bcd(input & 0x7f))
    }

    fn hours(&mut self) -> Result<Hours, Self::Error> {
        let input = self.read_register(Register::HOURS)?;
        Ok(Hours::H24(decode_bcd(input & 0x3f)))
    }

    fn time(&mut self) -> Result<NaiveTime, Self::Error> {
        let mut data = [0; 3];
        self.read_register_block(Register::VL_SECONDS, &mut data)?;
        let hours = decode_bcd(data[2] & 0x3f);
        let minutes = decode_bcd(data[1] & 0x7f);
        let seconds = decode_bcd(data[0]);
        NaiveTime::from_hms_opt(hours.into(), minutes.into(), seconds.into())
            .ok_or(Error::InvalidInputData)
    }

    fn weekday(&mut self) -> Result<u8, Self::Error> {
        let input = self.read_register(Register::WEEKDAYS)?;
        Ok(decode_bcd(input & 0x07))
    }

    fn day(&mut self) -> Result<u8, Self::Error> {
        let input = self.read_register(Register::DAYS)?;
        Ok(decode_bcd(input & 0x3f))
    }

    fn month(&mut self) -> Result<u8, Self::Error> {
        let input = self.read_register(Register::CENTURY_MONTHS)?;
        Ok(decode_bcd(input & 0x1f))
    }

    fn year(&mut self) -> Result<u16, Self::Error> {
        let mut data = [0_u8; 2];
        self.read_register_block(Register::CENTURY_MONTHS, &mut data)?;
        let century = (data[1] & BitFlags::C) != 0;
        let mut year = decode_bcd(data[0]) as u16;
        if century {
            year += 2000;
        } else {
            year += 1900;
        }
        Ok(year)
    }

    fn date(&mut self) -> Result<NaiveDate, Self::Error> {
        let mut data = [0_u8; 4];
        self.read_register_block(Register::DAYS, &mut data)?;
        let century = (data[2] & BitFlags::C) != 0;
        let mut year = decode_bcd(data[3]) as i32;
        if century {
            year += 2000;
        } else {
            year += 1900;
        }
        let month = decode_bcd(data[2] & 0x1f) as u32;
        let _weekday = decode_bcd(data[1] & 0x07);
        let day = decode_bcd(data[0] & 0x3f) as u32;
        NaiveDate::from_ymd_opt(year, month, day)
            .ok_or(Error::InvalidInputData)
    }

    fn set_seconds(&mut self, seconds: u8) -> Result<(), Self::Error> {
        if seconds > 59 {
            return Err(Error::InvalidInputData);
        }
        let payload = [
            Register::VL_SECONDS, //first register
            encode_bcd(seconds),
        ];
        self.i2c.write(DEVICE_ADDRESS, &payload).map_err(Error::I2C)
    }

    fn set_minutes(&mut self, minutes: u8) -> Result<(), Self::Error> {
        if minutes > 59 {
            return Err(Error::InvalidInputData);
        }
        let payload = [
            Register::MINUTES, //first register
            encode_bcd(minutes),
        ];
        self.i2c.write(DEVICE_ADDRESS, &payload).map_err(Error::I2C)
        
    }

    fn set_hours(&mut self, hours: Hours) -> Result<(), Self::Error> {
        let input = match hours {
            Hours::AM(h) if (1..=12).contains(&h) => h - 1,
            Hours::PM(h) if (1..=12).contains(&h) => h + 12 - 1,
            Hours::H24(h) if h <= 23 => h,
            _ => return Err(Error::InvalidInputData),
        };
        let payload = [
            Register::HOURS,
            encode_bcd(input),
        ];
        self.i2c.write(DEVICE_ADDRESS, &payload).map_err(Error::I2C)
    }

    fn set_time(&mut self, time: &NaiveTime) -> Result<(), Self::Error> {
        if time.hour() > 23 || time.minute() > 59 || time.second() > 59 {
            return Err(Error::InvalidInputData);
        }
        let payload = [
            Register::VL_SECONDS, //first register
            encode_bcd(time.second() as u8),
            encode_bcd(time.minute() as u8),
            encode_bcd(time.hour() as u8),
        ];
        self.i2c.write(DEVICE_ADDRESS, &payload).map_err(Error::I2C)
    }

    fn set_weekday(&mut self, weekday: u8) -> Result<(), Self::Error> {
        if !(1..=7).contains(&weekday) {
            return Err(Error::InvalidInputData);
        }
        self.write_register(Register::DAYS, encode_bcd(weekday-1))
    }

    fn set_day(&mut self, day: u8) -> Result<(), Self::Error> {
        if !(1..=31).contains(&day) {
            return Err(Error::InvalidInputData);
        }
        self.write_register(Register::DAYS, encode_bcd(day))
    }

    fn set_month(&mut self, month: u8) -> Result<(), Self::Error> {
        if !(1..=12).contains(&month) {
            return Err(Error::InvalidInputData);
        }
        let century = self.is_register_bit_flag_high(Register::CENTURY_MONTHS, BitFlags::C)?;
        let mut month = encode_bcd(month);
        if century {
            month |= BitFlags::C;
        }
        let payload = [
            Register::CENTURY_MONTHS,
            month,
        ];
        self.i2c.write(DEVICE_ADDRESS, &payload).map_err(Error::I2C)
    }

    fn set_year(&mut self, year: u16) -> Result<(), Self::Error> {
        if !(1900..=2099).contains(&year) {
            return Err(Error::InvalidInputData);
        }
        let mut year = year - 1900;
        if year > 99 {
            self.set_register_bit_flag(Register::CENTURY_MONTHS, BitFlags::C)?;
            year -= 100;
        }
        let payload = [
            Register::YEARS, //first register
            encode_bcd(year as u8),
        ];
        self.i2c.write(DEVICE_ADDRESS, &payload).map_err(Error::I2C)

    }

    fn set_date(&mut self, date: &NaiveDate) -> Result<(), Self::Error> {
        let (ad, year) = date.year_ce();
        if !ad || !(1900..=2099).contains(&year) {
            return Err(Error::InvalidInputData);
        }
        let mut year: i32 = year as i32 - 1900;
        let mut month = encode_bcd(date.month() as u8);
        if year > 99 {
            month |= BitFlags::C;
            year -= 100;
        }
        let payload = [
            Register::DAYS, //first register
            encode_bcd(date.day() as u8),
            encode_bcd(date.weekday() as u8),
            month, // with century bit set
            encode_bcd(year as u8),
        ];
        self.i2c.write(DEVICE_ADDRESS, &payload).map_err(Error::I2C)
        
    }
}
