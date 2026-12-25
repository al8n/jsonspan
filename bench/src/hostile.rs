//! The six hostile ways of reading from `hostile.py`, implemented identically for `W`
//! (`jsonspan::Cursor`) and `proto::Cursor<'a, M>` (`D`, `P`, `S-place`, `S-quotes`, `D-known`).

use jsonspan as w;
use jsonspan_bench::proto::{self, Mode};

use crate::common::{fold_str, mix_u64};

static W_NOBODY: w::Names<1> = w::Names::new(["zz"]).unwrap();
static W_A: w::Names<4> = w::Names::new(["a", "mm", "meanMm", "cm"]).unwrap();

static P_NOBODY: proto::Names<1> = proto::Names::new(["zz"]).unwrap();
static P_A: proto::Names<4> = proto::Names::new(["a", "mm", "meanMm", "cm"]).unwrap();

// ── W (existing jsonspan) implementations

pub fn w_all_read(text: &str) -> Result<u64, w::Error> {
  let mut c = w::Cursor::new(text, w::Limits::new());
  let mut stack: Vec<bool> = Vec::with_capacity(64);
  let mut acc = 0u64;
  loop {
    let k = c.kind()?;
    match k {
      w::Kind::Object => {
        acc = mix_u64(acc, 1 ^ (c.at() as u64));
        if c.enter_object()? {
          stack.push(true);
          let key = c.key()?;
          acc = fold_str(mix_u64(acc, 2), key.raw());
          continue;
        }
      }
      w::Kind::Array => {
        acc = mix_u64(acc, 3 ^ (c.at() as u64));
        if c.enter_array()? {
          stack.push(false);
          continue;
        }
      }
      w::Kind::Text => {
        let t = c.text()?;
        acc = fold_str(mix_u64(acc, 4 ^ u64::from(t.is_escaped())), t.raw());
      }
      w::Kind::Number => {
        let n = c.number()?;
        acc = fold_str(mix_u64(acc, 5), n);
      }
      w::Kind::Bool => {
        let b = c.bool()?;
        acc = mix_u64(acc, 6 + u64::from(b));
      }
      w::Kind::Null => {
        let ok = c.null()?;
        acc = mix_u64(acc, 8 + u64::from(ok));
      }
    }
    loop {
      let Some(&obj) = stack.last() else {
        c.end()?;
        return Ok(mix_u64(acc, c.at() as u64));
      };
      if obj {
        if c.next_member()? {
          let key = c.key()?;
          acc = fold_str(mix_u64(acc, 2), key.raw());
          break;
        }
      } else if c.next_element()? {
        break;
      }
      acc = mix_u64(acc, 9 ^ (c.at() as u64));
      stack.pop();
    }
  }
}

pub fn w_pass_once(text: &str) -> Result<u64, w::Error> {
  let mut c = w::Cursor::new(text, w::Limits::new());
  c.pass()?;
  c.end()?;
  Ok(mix_u64(11, c.at() as u64))
}

pub fn w_find_nothing(text: &str) -> Result<u64, w::Error> {
  let mut c = w::Cursor::new(text, w::Limits::new());
  if c.enter_object()? {
    let found = c.find(&W_NOBODY, |_| true)?;
    debug_assert!(found.is_none());
  }
  c.end()?;
  Ok(mix_u64(12, c.at() as u64))
}

pub fn w_list_pass(text: &str) -> Result<u64, w::Error> {
  let mut c = w::Cursor::new(text, w::Limits::new());
  let mut acc = 13u64;
  let obj = c.kind()? == w::Kind::Object;
  let mut more = if obj {
    c.enter_object()?
  } else {
    c.enter_array()?
  };
  while more {
    if obj {
      let k = c.key()?;
      acc = fold_str(acc, k.raw());
    }
    c.pass()?;
    acc = mix_u64(acc, c.at() as u64);
    more = if obj {
      c.next_member()?
    } else {
      c.next_element()?
    };
  }
  c.end()?;
  Ok(mix_u64(acc, c.at() as u64))
}

pub fn w_list_one_field(text: &str) -> Result<u64, w::Error> {
  let mut c = w::Cursor::new(text, w::Limits::new());
  let mut acc = 14u64;
  let obj = c.kind()? == w::Kind::Object;
  let mut more = if obj {
    c.enter_object()?
  } else {
    c.enter_array()?
  };
  while more {
    if obj {
      let k = c.key()?;
      acc = fold_str(acc, k.raw());
    }
    if c.kind()? != w::Kind::Object {
      c.pass()?;
      acc = mix_u64(acc, c.at() as u64);
    } else {
      let level = c.depth();
      if c.enter_object()?
        && let Some(idx) = c.find(&W_A, |_| true)?
      {
        acc = mix_u64(acc, idx as u64 + 1);
        c.pass()?;
      }
      while c.depth() > level {
        c.leave()?;
      }
      acc = mix_u64(acc, c.at() as u64);
    }
    more = if obj {
      c.next_member()?
    } else {
      c.next_element()?
    };
  }
  c.end()?;
  Ok(mix_u64(acc, c.at() as u64))
}

pub fn w_list_early(text: &str) -> Result<u64, w::Error> {
  let mut c = w::Cursor::new(text, w::Limits::new());
  let mut acc = 15u64;
  let obj = c.kind()? == w::Kind::Object;
  let mut more = if obj {
    c.enter_object()?
  } else {
    c.enter_array()?
  };
  while more {
    if obj {
      let k = c.key()?;
      acc = fold_str(acc, k.raw());
    }
    let level = c.depth();
    loop {
      match c.kind()? {
        w::Kind::Object => {
          if !c.enter_object()? {
            break;
          }
          let k = c.key()?;
          acc = fold_str(acc, k.raw());
        }
        w::Kind::Array => {
          if !c.enter_array()? {
            break;
          }
        }
        _ => {
          c.pass()?;
          break;
        }
      }
    }
    while c.depth() > level {
      c.leave()?;
    }
    acc = mix_u64(acc, c.at() as u64);
    more = if obj {
      c.next_member()?
    } else {
      c.next_element()?
    };
  }
  c.end()?;
  Ok(mix_u64(acc, c.at() as u64))
}

// ── proto::Cursor<'a, M> implementations (shared across D, P, S-place, S-quotes, D-known)

#[inline(always)]
pub fn p_all_read<M: Mode>(mut c: proto::Cursor<'_, M>) -> Result<u64, proto::Error> {
  let mut stack: Vec<bool> = Vec::with_capacity(64);
  let mut acc = 0u64;
  loop {
    let k = c.kind()?;
    match k {
      proto::Kind::Object => {
        acc = mix_u64(acc, 1 ^ (c.at() as u64));
        if c.enter_object()? {
          stack.push(true);
          let key = c.key()?;
          acc = fold_str(mix_u64(acc, 2), key.raw());
          continue;
        }
      }
      proto::Kind::Array => {
        acc = mix_u64(acc, 3 ^ (c.at() as u64));
        if c.enter_array()? {
          stack.push(false);
          continue;
        }
      }
      proto::Kind::Text => {
        let t = c.text()?;
        acc = fold_str(mix_u64(acc, 4 ^ u64::from(t.is_escaped())), t.raw());
      }
      proto::Kind::Number => {
        let n = c.number()?;
        acc = fold_str(mix_u64(acc, 5), n);
      }
      proto::Kind::Bool => {
        let b = c.bool()?;
        acc = mix_u64(acc, 6 + u64::from(b));
      }
      proto::Kind::Null => {
        let ok = c.null()?;
        acc = mix_u64(acc, 8 + u64::from(ok));
      }
    }
    loop {
      let Some(&obj) = stack.last() else {
        c.end()?;
        return Ok(mix_u64(acc, c.at() as u64));
      };
      if obj {
        if c.next_member()? {
          let key = c.key()?;
          acc = fold_str(mix_u64(acc, 2), key.raw());
          break;
        }
      } else if c.next_element()? {
        break;
      }
      acc = mix_u64(acc, 9 ^ (c.at() as u64));
      stack.pop();
    }
  }
}

#[inline(always)]
pub fn p_pass_once<M: Mode>(mut c: proto::Cursor<'_, M>) -> Result<u64, proto::Error> {
  c.pass()?;
  c.end()?;
  Ok(mix_u64(11, c.at() as u64))
}

#[inline(always)]
pub fn p_find_nothing<M: Mode>(mut c: proto::Cursor<'_, M>) -> Result<u64, proto::Error> {
  if c.enter_object()? {
    let found = c.find(&P_NOBODY, |_| true)?;
    debug_assert!(found.is_none());
  }
  c.end()?;
  Ok(mix_u64(12, c.at() as u64))
}

#[inline(always)]
pub fn p_list_pass<M: Mode>(mut c: proto::Cursor<'_, M>) -> Result<u64, proto::Error> {
  let mut acc = 13u64;
  let obj = c.kind()? == proto::Kind::Object;
  let mut more = if obj {
    c.enter_object()?
  } else {
    c.enter_array()?
  };
  while more {
    if obj {
      let k = c.key()?;
      acc = fold_str(acc, k.raw());
    }
    c.pass()?;
    acc = mix_u64(acc, c.at() as u64);
    more = if obj {
      c.next_member()?
    } else {
      c.next_element()?
    };
  }
  c.end()?;
  Ok(mix_u64(acc, c.at() as u64))
}

#[inline(always)]
pub fn p_list_one_field<M: Mode>(mut c: proto::Cursor<'_, M>) -> Result<u64, proto::Error> {
  let mut acc = 14u64;
  let obj = c.kind()? == proto::Kind::Object;
  let mut more = if obj {
    c.enter_object()?
  } else {
    c.enter_array()?
  };
  while more {
    if obj {
      let k = c.key()?;
      acc = fold_str(acc, k.raw());
    }
    if c.kind()? != proto::Kind::Object {
      c.pass()?;
      acc = mix_u64(acc, c.at() as u64);
    } else {
      let level = c.depth();
      if c.enter_object()?
        && let Some(idx) = c.find(&P_A, |_| true)?
      {
        acc = mix_u64(acc, idx as u64 + 1);
        c.pass()?;
      }
      while c.depth() > level {
        c.leave()?;
      }
      acc = mix_u64(acc, c.at() as u64);
    }
    more = if obj {
      c.next_member()?
    } else {
      c.next_element()?
    };
  }
  c.end()?;
  Ok(mix_u64(acc, c.at() as u64))
}

#[inline(always)]
pub fn p_list_early<M: Mode>(mut c: proto::Cursor<'_, M>) -> Result<u64, proto::Error> {
  let mut acc = 15u64;
  let obj = c.kind()? == proto::Kind::Object;
  let mut more = if obj {
    c.enter_object()?
  } else {
    c.enter_array()?
  };
  while more {
    if obj {
      let k = c.key()?;
      acc = fold_str(acc, k.raw());
    }
    let level = c.depth();
    loop {
      match c.kind()? {
        proto::Kind::Object => {
          if !c.enter_object()? {
            break;
          }
          let k = c.key()?;
          acc = fold_str(acc, k.raw());
        }
        proto::Kind::Array => {
          if !c.enter_array()? {
            break;
          }
        }
        _ => {
          c.pass()?;
          break;
        }
      }
    }
    while c.depth() > level {
      c.leave()?;
    }
    acc = mix_u64(acc, c.at() as u64);
    more = if obj {
      c.next_member()?
    } else {
      c.next_element()?
    };
  }
  c.end()?;
  Ok(mix_u64(acc, c.at() as u64))
}
