// Oracle's managed provider runs only in the isolated database worker.
// The transport, transaction coordinator and cancellation policy remain shared.
using System;
using System.Data;
using System.Data.Common;
using System.Data.Odbc;
using System.Globalization;
using System.Text;
using System.Collections.Generic;
using System.Web.Script.Serialization;
using Oracle.ManagedDataAccess.Client;
using Oracle.ManagedDataAccess.Types;

static class OracleProvider {
    public static string Stage(DbCommand command,string id,Action<string> send,Func<bool> stopped) {
        var names=new List<string>();var affinities=new List<string>();var types=new List<string>();var rows=new List<object[]>();
        var serializer=new JavaScriptSerializer{MaxJsonLength=16*1024*1024};long total=0,chunkBytes=0;int count=0,chunks=0;
        using(var reader=command.ExecuteReader(CommandBehavior.SequentialAccess)) {
            if(reader.FieldCount<1||reader.FieldCount>1024)throw new InvalidOperationException("Oracle column limit");
            for(int i=0;i<reader.FieldCount;i++) {
                string type=reader.GetDataTypeName(i).ToUpperInvariant();
                if(reader.GetProviderSpecificFieldType(i)==typeof(OracleDecimal))type="NUMBER";
                if(!(type=="NUMBER"||type=="DECIMAL"||type=="NUMERIC"||type=="VARCHAR2"||type=="VARCHAR"||type=="NVARCHAR2"||type=="CHAR"||type=="NCHAR"||type=="CLOB"||type=="NCLOB"||type=="DATE"||type=="TIMESTAMP"))throw new NotSupportedException("Oracle staging type is not verified: "+type);
                string name=reader.GetName(i);if(String.IsNullOrEmpty(name)||name.IndexOf('\0')>=0)throw new InvalidOperationException();
                Type field=reader.GetFieldType(i);
                bool integer=type=="NUMBER" && (field==typeof(byte)||field==typeof(short)||field==typeof(int)||field==typeof(long));
                names.Add(name);types.Add(type);affinities.Add(integer?"integer":type=="NUMBER"||type=="DECIMAL"||type=="NUMERIC"?"decimal":"text");
            }
            while(reader.Read()) {
                if(stopped())throw new OperationCanceledException();
                if(count>=100000)throw new InvalidOperationException("Oracle stage row limit");
                var row=new object[names.Count];long rowBytes=(long)names.Count*64+32;
                for(int i=0;i<row.Length;i++) {
                    if(reader.IsDBNull(i)){row[i]=new{t="null",v=(string)null};continue;}
                    string type=types[i],value;
                    if(type=="NUMBER"||type=="DECIMAL"||type=="NUMERIC")value=Number(reader,i);
                    else if(type=="DATE"||type=="TIMESTAMP")value=Date(reader,i);
                    else {bool clipped;value=Text(reader,i,1000000,out clipped);if(clipped)throw new InvalidOperationException("Oracle stage cell limit");}
                    int bytes=new UTF8Encoding(false,true).GetByteCount(value);if(bytes>1000000)throw new InvalidOperationException("Oracle stage cell size limit");
                    if(affinities[i]=="integer")Int64.Parse(value,CultureInfo.InvariantCulture);
                    rowBytes+=bytes;row[i]=new{t=affinities[i],v=value};
                }
                total+=rowBytes;if(total>64L*1024*1024)throw new InvalidOperationException("Oracle stage size limit");
                rows.Add(row);count++;chunkBytes+=rowBytes;
                if(rows.Count>=256||chunkBytes>=256*1024){send("STAGE_CHUNK\t"+id+"\t"+chunks+"\t"+Convert.ToBase64String(Encoding.UTF8.GetBytes(serializer.Serialize(new{columns=names,affinities=affinities,rows=rows}))));chunks++;rows.Clear();chunkBytes=0;}
            }
        }
        if(stopped())throw new OperationCanceledException();
        if(rows.Count>0||chunks==0){send("STAGE_CHUNK\t"+id+"\t"+chunks+"\t"+Convert.ToBase64String(Encoding.UTF8.GetBytes(serializer.Serialize(new{columns=names,affinities=affinities,rows=rows}))));chunks++;}
        return serializer.Serialize(new{chunks=chunks,truncated=false});
    }
    static string Attribute(OdbcConnectionStringBuilder settings,string name) {
        object value;
        if(!settings.TryGetValue(name,out value))return "";
        string text=Convert.ToString(value,CultureInfo.InvariantCulture);
        if(text.Length>=2 && text[0]=='{' && text[text.Length-1]=='}')text=text.Substring(1,text.Length-2).Replace("}}","}");
        return text;
    }
    public static DbConnection CreateConnection(OdbcConnectionStringBuilder settings) {
        var builder=new OracleConnectionStringBuilder();
        builder.DataSource=Attribute(settings,"DBQ");
        builder.UserID=Attribute(settings,"UID");
        if(builder.UserID.Length==0)builder.UserID=Attribute(settings,"User ID");
        builder.Password=Attribute(settings,"PWD");
        if(builder.Password.Length==0)builder.Password=Attribute(settings,"Password");
        builder.Pooling=false;
        builder.ConnectionTimeout=20;
        if(builder.DataSource.Length==0 || builder.UserID.Length==0)throw new FormatException();
        return new OracleConnection(builder.ConnectionString);
    }
    public static DbParameter Parameter(object value) {
        var parameter=new OracleParameter();
        if(value is string) {
            string text=(string)value;
            parameter.OracleDbType=text.Length>2000 || Encoding.UTF8.GetByteCount(text)>4000?OracleDbType.NClob:OracleDbType.NVarchar2;
            parameter.Size=Math.Max(1,text.Length);
        }
        parameter.Value=value;return parameter;
    }
    public static void AfterOpen(DbConnection connection) {
        foreach(string setting in new[]{"NLS_CALENDAR='GREGORIAN'","NLS_NUMERIC_CHARACTERS='.,'","NLS_DATE_FORMAT='YYYY-MM-DD HH24:MI:SS'","NLS_TIMESTAMP_FORMAT='YYYY-MM-DD HH24:MI:SS.FF9'","NLS_TIMESTAMP_TZ_FORMAT='YYYY-MM-DD HH24:MI:SS.FF9 TZH:TZM'"}) {
            using(var command=connection.CreateCommand()){command.CommandTimeout=20;command.CommandText="ALTER SESSION SET "+setting;command.ExecuteNonQuery();}
        }
    }
    public static string Number(DbDataReader reader,int ordinal) {
        var oracle=(OracleDataReader)reader;
        var number=oracle.GetOracleDecimal(ordinal);
        if(number.IsNull)return null;
        return number.ToString();
    }
    public static string Text(DbDataReader reader,int ordinal,int maximum,out bool clipped) {
        string type=reader.GetDataTypeName(ordinal).ToUpperInvariant();string value;
        var oracle=(OracleDataReader)reader;
        if(type=="CLOB"||type=="NCLOB") {
            var text=new StringBuilder();var buffer=new char[4096];
            using(var lob=oracle.GetOracleClob(ordinal)) {
                while(text.Length<maximum*2+2) {
                    int count=lob.Read(buffer,0,Math.Min(buffer.Length,maximum*2+2-text.Length));
                    if(count==0)break;text.Append(buffer,0,count);
                }
            }
            value=text.ToString();
        } else {
            long length=reader.GetChars(ordinal,0,null,0,0);
            if(length<0 || length>maximum*2+2)throw new InvalidOperationException("Oracle text length exceeds limit");
            value=reader.GetString(ordinal);
        }
        int position=0,scalars=0;
        while(position<value.Length && scalars<maximum){if(Char.IsHighSurrogate(value[position])&&position+1<value.Length&&Char.IsLowSurrogate(value[position+1]))position+=2;else position++;scalars++;}
        clipped=position<value.Length;
        string result=clipped?value.Substring(0,position)+"…(切り詰め)":value;
        new UTF8Encoding(false,true).GetByteCount(result);return result;
    }
    public static string Date(DbDataReader reader,int ordinal) {
        var oracle=(OracleDataReader)reader;
        string type=reader.GetDataTypeName(ordinal).ToUpperInvariant();
        Type provider=reader.GetProviderSpecificFieldType(ordinal);
        if(provider==typeof(OracleTimeStampTZ)||provider==typeof(OracleTimeStampLTZ)) {
            var value=provider==typeof(OracleTimeStampTZ)?oracle.GetOracleTimeStampTZ(ordinal):oracle.GetOracleTimeStampLTZ(ordinal).ToOracleTimeStampTZ();
            TimeSpan offset=value.GetTimeZoneOffset();
            return String.Format(CultureInfo.InvariantCulture,"{0:D4}-{1:D2}-{2:D2} {3:D2}:{4:D2}:{5:D2}.{6:D9}{7}{8:D2}:{9:D2}",value.Year,value.Month,value.Day,value.Hour,value.Minute,value.Second,value.Nanosecond,offset.Ticks<0?"-":"+",Math.Abs((int)offset.TotalMinutes)/60,Math.Abs((int)offset.TotalMinutes)%60);
        }
        if(type.StartsWith("TIMESTAMP")) {
            var value=oracle.GetOracleTimeStamp(ordinal);
            return String.Format(CultureInfo.InvariantCulture,"{0:D4}-{1:D2}-{2:D2} {3:D2}:{4:D2}:{5:D2}.{6:D9}",value.Year,value.Month,value.Day,value.Hour,value.Minute,value.Second,value.Nanosecond);
        }
        return reader.GetDateTime(ordinal).ToString("yyyy-MM-dd HH:mm:ss",CultureInfo.InvariantCulture);
    }
    public static void Prepare(DbCommand command) {
        var oracle=(OracleCommand)command;
        oracle.BindByName=false;
        if(command.Parameters.Count==0)return;
        // Preserve quoted literals, Oracle q-quotes, identifiers and comments.
        // Only transport-level positional question marks become Oracle binds.
        string sql=command.CommandText;var result=new StringBuilder();int bind=0;
        for(int i=0;i<sql.Length;i++) {
            char c=sql[i];
            if((c=='q'||c=='Q') && i+2<sql.Length && sql[i+1]=='\'') {
                char opening=sql[i+2],closing=opening=='['?']':opening=='('?')':opening=='{'?'}':opening=='<'?'>':opening;
                int end=i+3;while(end+1<sql.Length && !(sql[end]==closing && sql[end+1]=='\''))end++;
                if(end+1>=sql.Length)throw new FormatException();result.Append(sql,i,end+2-i);i=end+1;continue;
            }
            if(c=='\''||c=='"') {
                int end=i+1;bool closed=false;
                while(end<sql.Length){if(sql[end]==c){if(end+1<sql.Length&&sql[end+1]==c){end+=2;continue;}closed=true;break;}end++;}
                if(!closed)throw new FormatException();result.Append(sql,i,end+1-i);i=end;continue;
            }
            if(c=='-'&&i+1<sql.Length&&sql[i+1]=='-') {int end=sql.IndexOf('\n',i);if(end<0)end=sql.Length;result.Append(sql,i,end-i);i=end-1;continue;}
            if(c=='/'&&i+1<sql.Length&&sql[i+1]=='*') {int end=sql.IndexOf("*/",i+2,StringComparison.Ordinal);if(end<0)throw new FormatException();result.Append(sql,i,end+2-i);i=end+1;continue;}
            if(c=='?')result.Append(":veq_bind_"+(bind++).ToString(CultureInfo.InvariantCulture));else result.Append(c);
        }
        if(bind!=command.Parameters.Count)throw new FormatException();
        for(int i=0;i<bind;i++)command.Parameters[i].ParameterName="veq_bind_"+i.ToString(CultureInfo.InvariantCulture);
        command.CommandText=result.ToString();
    }
}
